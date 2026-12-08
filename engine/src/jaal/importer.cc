#include "jaal/importer.h"

#include <algorithm>
#include <map>
#include <set>
#include <utility>
#include "base/files/scoped_temp_dir.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/sequenced_task_runner.h"
#include "base/task/thread_pool.h"
#include "chrome/browser/affiliations/affiliation_service_factory.h"
#include "chrome/browser/bookmarks/bookmark_model_factory.h"
#include "chrome/browser/extensions/webstore_install_with_prompt.h"
#include "chrome/browser/history/history_service_factory.h"
#include "chrome/browser/importer/external_process_importer_host.h"
#include "chrome/browser/importer/profile_writer.h"
#include "chrome/browser/password_manager/factories/account_password_store_factory.h"
#include "chrome/browser/password_manager/factories/profile_password_store_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/search_engines/template_url_service_factory.h"
#include "chrome/grit/generated_resources.h"
#include "components/bookmarks/browser/bookmark_node.h"
#include "components/history/core/browser/history_backend.h"
#include "components/history/core/browser/history_database.h"
#include "components/history/core/browser/history_db_task.h"
#include "components/history/core/browser/history_types.h"
#include "components/history/core/browser/url_row.h"
#include "components/history/core/browser/history_service.h"
#include "components/keyed_service/core/service_access_type.h"
#include "components/password_manager/core/browser/import/import_results.h"
#include "components/password_manager/core/browser/import/password_importer.h"
#include "components/password_manager/core/browser/password_form.h"
#include "components/password_manager/core/browser/ui/saved_passwords_presenter.h"
#include "components/search_engines/template_url.h"
#include "components/search_engines/template_url_data.h"
#include "components/search_engines/template_url_service.h"
#include "components/user_data_importer/common/imported_bookmark_entry.h"
#include "components/user_data_importer/common/importer_data_types.h"
#include "content/public/browser/service_process_host.h"
#include "extensions/browser/extension_registry.h"
#include "mojo/public/cpp/bindings/callback_helpers.h"
namespace jaal {

namespace {

// Pages and bookmarks written per task. Small enough that a big history
// moves the app's progress bar in many steps, never in one jump.
constexpr size_t kHistoryBatch = 200;
constexpr int kBookmarkBatch = 100;

// The order items run in, whatever order the request names them.
constexpr const char* kItemOrder[] = {"bookmarks", "history", "passwords",
                                      "search_engine", "sidebar", "extensions"};

constexpr base::TaskTraits kFileTraits = {
    base::MayBlock(), base::TaskPriority::USER_VISIBLE,
    base::TaskShutdownBehavior::CONTINUE_ON_SHUTDOWN};

// Setup asks for consent once, for the list from the scan. Chrome still
// fetches the store's manifest and installs and verifies its own CRX.
class ApprovedWebStoreInstall final
    : public extensions::WebstoreInstallWithPrompt {
 public:
  ApprovedWebStoreInstall(const std::string& id,
                          Profile* profile,
                          Callback callback)
      : WebstoreInstallWithPrompt(id, profile, nullptr, std::move(callback)) {
    set_show_post_install_ui(false);
  }

 private:
  ~ApprovedWebStoreInstall() override = default;
  std::unique_ptr<extensions::InstallPromptData> CreateInstallPrompt()
      const override {
    return nullptr;
  }
};

// Writes one batch of pages on the history thread, leaving out each page
// whose last visit the profile already has at that time or later: a page an
// earlier import brought, or one the user has visited since.
class AddHistoryTask : public history::HistoryDBTask {
 public:
  AddHistoryTask(history::URLRows rows,
                 history::VisitSource source,
                 base::OnceCallback<void(int added, int skipped)> done)
      : rows_(std::move(rows)), source_(source), done_(std::move(done)) {}

  bool RunOnDBThread(history::HistoryBackend* backend,
                     history::HistoryDatabase* db) override {
    history::URLRows fresh;
    for (const history::URLRow& row : rows_) {
      history::URLRow existing;
      if (db->GetRowForURL(row.url(), &existing) &&
          existing.last_visit() >= row.last_visit()) {
        ++skipped_;
        continue;
      }
      fresh.push_back(row);
    }
    added_ = static_cast<int>(fresh.size());
    if (!fresh.empty()) {
      // As Chromium's own importers write history (ProfileWriter): one
      // visit per page at its last visit.
      backend->AddPagesWithDetails(fresh, source_);
    }
    return true;
  }

  void DoneRunOnMainThread() override {
    std::move(done_).Run(added_, skipped_);
  }

 private:
  history::URLRows rows_;
  history::VisitSource source_;
  base::OnceCallback<void(int, int)> done_;
  int added_ = 0;
  int skipped_ = 0;
};

// Chromium's Firefox importer writes through a ProfileWriter. This one hands
// bookmarks and history to the Importer, which writes them as it writes a
// Chromium browser's: under "Imported from Firefox", in batches, nothing
// twice.
class FirefoxProfileWriter : public ProfileWriter {
 public:
  FirefoxProfileWriter(Profile* profile, base::WeakPtr<Importer> importer)
      : ProfileWriter(profile), importer_(std::move(importer)) {}

  void AddHistoryPage(const history::URLRows& page,
                      history::VisitSource visit_source) override {
    if (importer_) {
      importer_->AddHistory(page, visit_source);
    }
  }

  void AddBookmarks(
      const std::vector<user_data_importer::ImportedBookmarkEntry>& bookmarks,
      const std::u16string& top_level_folder_name) override {
    if (importer_) {
      importer_->AddFirefoxBookmarks(bookmarks);
    }
  }

  // Passwords go into the profile's password store as Chrome's own Firefox
  // import puts them; the Importer only counts them.
  void AddPasswordForm(const password_manager::PasswordForm& form) override {
    ProfileWriter::AddPasswordForm(form);
    if (importer_ && !form.blocked_by_user) {
      importer_->AddedFirefoxPassword();
    }
  }

 private:
  ~FirefoxProfileWriter() override = default;

  base::WeakPtr<Importer> importer_;
};

std::pair<std::unique_ptr<base::ScopedTempDir>,
          base::expected<import::FirefoxCounts, std::string>>
CopyFirefoxProfile(const base::FilePath& profile_dir,
                   bool places,
                   bool passwords) {
  auto copy = std::make_unique<base::ScopedTempDir>();
  if (!copy->CreateUniqueTempDir()) {
    return {nullptr, base::unexpected(import::kUnreadable)};
  }
  auto counts = import::CopyFirefoxProfile(profile_dir, copy->GetPath(),
                                           places, passwords);
  return {std::move(copy), std::move(counts)};
}

// A copy of a profile's keys for the Primary Password check, or null.
std::unique_ptr<base::ScopedTempDir> CopyFirefoxKeys(
    const base::FilePath& profile_dir) {
  auto copy = std::make_unique<base::ScopedTempDir>();
  if (!copy->CreateUniqueTempDir() ||
      !import::CopyFirefoxKeys(profile_dir, copy->GetPath()).has_value()) {
    return nullptr;
  }
  return copy;
}

// A temporary folder is deleted off the UI thread: deleting files blocks.
void DeleteSoon(std::unique_ptr<base::ScopedTempDir> dir) {
  if (dir) {
    base::ThreadPool::PostTask(
        FROM_HERE, kFileTraits,
        base::BindOnce([](std::unique_ptr<base::ScopedTempDir>) {},
                       std::move(dir)));
  }
}

const char* PasswordErrorReason(password_manager::ImportEntry::Status status) {
  using Status = password_manager::ImportEntry::Status;
  switch (status) {
    case Status::MISSING_PASSWORD:
      return "missing_password";
    case Status::MISSING_URL:
      return "missing_url";
    case Status::INVALID_URL:
      return "invalid_url";
    case Status::LONG_URL:
      return "long_url";
    case Status::LONG_PASSWORD:
      return "long_password";
    case Status::LONG_USERNAME:
      return "long_username";
    case Status::LONG_NOTE:
    case Status::LONG_CONCATENATED_NOTE:
      return "long_note";
    default:
      return "unknown";
  }
}

const char* PasswordFileError(password_manager::ImportResults::Status status) {
  using Status = password_manager::ImportResults::Status;
  switch (status) {
    case Status::IO_ERROR:
      return "io_error";
    case Status::BAD_FORMAT:
      return "bad_format";
    case Status::MAX_FILE_SIZE:
      return "too_big";
    case Status::NUM_PASSWORDS_EXCEEDED:
      return "too_many";
    default:
      return "unknown";
  }
}

}  // namespace

Importer::Importer(base::RepeatingClosure on_sources,
                   base::RepeatingClosure on_progress)
    : on_sources_(std::move(on_sources)),
      on_progress_(std::move(on_progress)) {}

Importer::~Importer() {
  DeleteSoon(std::move(firefox_copy_));
  DeleteSoon(std::move(key_copy_));
}

// Scanning ----------------------------------------------------------------

void Importer::Scan() {
  if (scanning_) {
    return;
  }
  scanning_ = true;
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, kFileTraits, base::BindOnce([] {
        return import::Scan(import::RootsFromEnvironment());
      }),
      base::BindOnce(&Importer::OnScanned, weak_factory_.GetWeakPtr()));
}

void Importer::OnScanned(base::DictValue sources) {
  pending_sources_ = std::move(sources);
  key_checks_.clear();
  // Each Firefox or Zen profile with saved logins and Firefox's NSS library
  // found is asked, before setup sees the list, whether a Primary Password
  // locks its passwords.
  for (const base::Value& browser : *pending_sources_->FindList("browsers")) {
    const std::string& id = *browser.GetDict().FindString("id");
    if (id != "firefox" && id != "zen") {
      continue;
    }
    for (const base::Value& profile : *browser.GetDict().FindList("profiles")) {
      const base::DictValue& dict = profile.GetDict();
      const std::string* nss_dir = dict.FindString("nss_dir");
      if (dict.FindInt("password_count").value_or(0) > 0 && nss_dir &&
          !nss_dir->empty()) {
        key_checks_.push_back(
            {.browser = id,
             .profile = *dict.FindString("dir"),
             .nss_dir = base::FilePath::FromUTF8Unsafe(*nss_dir),
             .profile_dir =
                 base::FilePath::FromUTF8Unsafe(*dict.FindString("path"))});
      }
    }
  }
  CheckNextKeys();
}

void Importer::CheckNextKeys() {
  if (key_checks_.empty()) {
    // The utility process ends with its last remote.
    key_checker_.reset();
    scanning_ = false;
    sources_ = std::move(pending_sources_);
    pending_sources_.reset();
    on_sources_.Run();
    return;
  }
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, kFileTraits,
      base::BindOnce(&CopyFirefoxKeys, key_checks_.front().profile_dir),
      base::BindOnce(&Importer::OnKeysCopied, weak_factory_.GetWeakPtr()));
}

void Importer::OnKeysCopied(std::unique_ptr<base::ScopedTempDir> copy) {
  if (!copy) {
    OnKeysChecked(chrome::mojom::FirefoxKeyState::kUnavailable);
    return;
  }
  key_copy_ = std::move(copy);
  // The check loads Firefox's nss3.dll, so it runs where Chrome's own
  // Firefox import does: the unsandboxed profile import utility process,
  // never the browser process.
  if (!key_checker_.is_bound() || !key_checker_.is_connected()) {
    key_checker_.reset();
    content::ServiceProcessHost::Launch(
        key_checker_.BindNewPipeAndPassReceiver(),
        content::ServiceProcessHost::Options()
            .WithDisplayName(IDS_UTILITY_PROCESS_PROFILE_IMPORTER_NAME)
            .Pass());
  }
  // A crashed utility process answers kUnavailable.
  key_checker_->CheckFirefoxPrimaryPassword(
      key_checks_.front().nss_dir, key_copy_->GetPath(),
      mojo::WrapCallbackWithDefaultInvokeIfNotRun(
          base::BindOnce(&Importer::OnKeysChecked, weak_factory_.GetWeakPtr()),
          chrome::mojom::FirefoxKeyState::kUnavailable));
}

void Importer::OnKeysChecked(chrome::mojom::FirefoxKeyState state) {
  using chrome::mojom::FirefoxKeyState;
  DeleteSoon(std::move(key_copy_));
  const KeyCheck check = std::move(key_checks_.front());
  key_checks_.pop_front();
  import::SetFirefoxPasswordState(
      *pending_sources_, check.browser, check.profile,
      state == FirefoxKeyState::kNoPrimaryPassword ? import::kReadable
      : state == FirefoxKeyState::kPrimaryPassword
          ? import::kPrimaryPassword
          : import::kPasswordsUnknown);
  CheckNextKeys();
}

// Starting ----------------------------------------------------------------

void Importer::Reset() {
  started_ = true;
  running_ = true;
  items_.clear();
  error_.clear();
  search_engine_.clear();
  sidebar_.reset();
  extensions_.clear();
  passwords_csv_.clear();
  passwords_added_ = 0;
  passwords_kept_ = 0;
  password_errors_ = base::ListValue();
  bookmark_ops_.clear();
  bookmark_nodes_.clear();
  next_bookmark_op_ = 0;
  writing_bookmarks_ = false;
  import_folder_ = nullptr;
  history_batches_.clear();
  writing_history_ = false;
  pending_engine_.reset();
  firefox_ended_ = false;
}

jaal_status Importer::Start(Profile* profile, const std::string& request) {
  if (!sources_) {
    return JAAL_ERR_CANCELLED;
  }
  if (running_) {
    return JAAL_ERR_DENIED;
  }
  std::optional<base::DictValue> dict =
      base::JSONReader::ReadDict(request, base::JSON_PARSE_RFC);
  if (!dict) {
    return JAAL_ERR_INVALID;
  }
  const std::string* browser = dict->FindString("browser");
  const std::string* profile_dir = dict->FindString("profile");
  const base::ListValue* items = dict->FindList("items");
  if (!browser || !profile_dir || !items || items->empty()) {
    return JAAL_ERR_INVALID;
  }
  std::optional<import::Source> source =
      import::FindSource(*sources_, *browser, *profile_dir);
  if (!source) {
    return JAAL_ERR_INVALID;
  }
  std::set<std::string> asked;
  for (const base::Value& item : *items) {
    if (!item.is_string() ||
        std::ranges::find(source->items, item.GetString()) ==
            source->items.end()) {
      return JAAL_ERR_INVALID;
    }
    asked.insert(item.GetString());
  }
  Reset();
  profile_ = profile;
  source_ = std::move(*source);
  for (const char* name : kItemOrder) {
    if (asked.contains(name)) {
      items_.push_back({.name = name});
    }
  }
  // Posted: the app hears of progress only after the call returns.
  base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE,
      base::BindOnce(&Importer::RunNextItem, weak_factory_.GetWeakPtr()));
  Changed();
  return JAAL_OK;
}

Importer::Item* Importer::FindItem(const std::string& name) {
  auto it = std::ranges::find(items_, name, &Item::name);
  return it == items_.end() ? nullptr : &*it;
}

void Importer::Changed() {
  on_progress_.Run();
}

void Importer::RunNextItem() {
  if (!running_) {
    return;
  }
  auto next = std::ranges::find(items_, "waiting", &Item::state);
  if (next == items_.end()) {
    Finish();
    return;
  }
  next->state = "running";
  Changed();
  const std::string& name = next->name;
  const base::FilePath& dir = source_.profile_dir;
  auto weak = weak_factory_.GetWeakPtr();
  if (source_.firefox &&
      (name == "bookmarks" || name == "history" || name == "passwords")) {
    // Chromium's FirefoxImporter brings all three, in one run.
    StartFirefox();
  } else if (name == "bookmarks") {
    base::ThreadPool::PostTaskAndReplyWithResult(
        FROM_HERE, kFileTraits,
        base::BindOnce(&import::ReadChromiumBookmarks, dir),
        base::BindOnce(&Importer::OnBookmarksRead, weak));
  } else if (name == "history") {
    base::ThreadPool::PostTaskAndReplyWithResult(
        FROM_HERE, kFileTraits,
        base::BindOnce(&import::ReadChromiumHistory, dir),
        base::BindOnce(&Importer::OnHistoryRead, weak));
  } else if (name == "search_engine") {
    base::ThreadPool::PostTaskAndReplyWithResult(
        FROM_HERE, kFileTraits,
        base::BindOnce(&import::ReadChromiumSearchEngine, dir),
        base::BindOnce(&Importer::OnSearchEngineRead, weak));
  } else if (name == "sidebar") {
    auto read = source_.browser == "zen" ? import::ReadZenSidebar
                                         : import::ReadArcSidebar;
    base::ThreadPool::PostTaskAndReplyWithResult(
        FROM_HERE, kFileTraits, base::BindOnce(read, source_.sidebar_file),
        base::BindOnce(&Importer::OnSidebarRead, weak));
  } else if (name == "extensions") {
    next->total = static_cast<int>(source_.extensions.size());
    InstallNextExtension();
  }
}

void Importer::FinishItem(Item& item, const std::string& error) {
  item.state = error.empty() ? "done" : "failed";
  item.error = error;
  if (error.empty()) {
    item.total = item.done;
  }
  Changed();
  RunNextItem();
}

void Importer::Finish(const std::string& error) {
  running_ = false;
  error_ = error;
  bookmark_model_observation_.Reset();
  template_urls_loaded_ = {};
  Changed();
}

void Importer::OnProfileWillBeDestroyed(Profile* profile) {
  if (!running_ || profile_ != profile) {
    return;
  }
  for (Item& item : items_) {
    if (item.state != "done") {
      item.state = "failed";
      item.error = "profile_closed";
    }
  }
  profile_ = nullptr;
  history_tasks_.TryCancelAll();
  passwords_presenter_.reset();
  password_importer_.reset();
  Finish("profile_closed");
}

// Bookmarks ----------------------------------------------------------------

// static
void Importer::FlattenBookmarks(const std::vector<import::Bookmark>& bookmarks,
                                int parent,
                                std::vector<BookmarkOp>& ops) {
  for (const import::Bookmark& bookmark : bookmarks) {
    ops.push_back({.parent = parent,
                   .title = bookmark.title,
                   .url = bookmark.url,
                   .added = bookmark.added});
    if (bookmark.url.is_empty()) {
      FlattenBookmarks(bookmark.children, static_cast<int>(ops.size()) - 1,
                       ops);
    }
  }
}

void Importer::OnBookmarksRead(
    base::expected<std::vector<import::Bookmark>, std::string> bookmarks) {
  Item* item = FindItem("bookmarks");
  if (!running_ || !item || !profile_) {
    return;
  }
  if (!bookmarks.has_value()) {
    FinishItem(*item, bookmarks.error());
    return;
  }
  item->total = import::CountBookmarks(*bookmarks);
  FlattenBookmarks(*bookmarks, -1, bookmark_ops_);
  writing_bookmarks_ = true;
  Changed();
  bookmarks::BookmarkModel* model =
      BookmarkModelFactory::GetForBrowserContext(profile_);
  if (!model->loaded()) {
    bookmark_model_observation_.Observe(model);
    return;
  }
  WriteBookmarkBatch();
}

void Importer::BookmarkModelLoaded(bool ids_reassigned) {
  bookmark_model_observation_.Reset();
  WriteBookmarkBatch();
}

const bookmarks::BookmarkNode* Importer::ImportFolder() {
  if (import_folder_) {
    return import_folder_;
  }
  bookmarks::BookmarkModel* model =
      BookmarkModelFactory::GetForBrowserContext(profile_);
  const bookmarks::BookmarkNode* bar = model->bookmark_bar_node();
  // One folder per browser, kept across imports, so importing again only
  // adds what is new.
  const std::u16string name =
      u"Imported from " + base::UTF8ToUTF16(source_.name);
  auto it = std::ranges::find_if(bar->children(), [&](const auto& node) {
    return node->is_folder() && node->GetTitle() == name;
  });
  import_folder_ = it != bar->children().end()
                       ? it->get()
                       : model->AddFolder(bar, bar->children().size(), name);
  return import_folder_;
}

void Importer::WriteBookmarkBatch() {
  Item* item = FindItem("bookmarks");
  if (!running_ || !item || !profile_) {
    return;
  }
  bookmarks::BookmarkModel* model =
      BookmarkModelFactory::GetForBrowserContext(profile_);
  bookmark_nodes_.resize(bookmark_ops_.size());
  model->BeginExtensiveChanges();
  int written = 0;
  while (next_bookmark_op_ < bookmark_ops_.size() &&
         written < kBookmarkBatch) {
    const size_t index = next_bookmark_op_++;
    const BookmarkOp& op = bookmark_ops_[index];
    const bookmarks::BookmarkNode* parent =
        op.parent < 0 ? ImportFolder() : bookmark_nodes_[op.parent].get();
    if (!parent) {
      continue;
    }
    // A folder or page already there, from an earlier import, is reused or
    // skipped rather than added again.
    auto same = std::ranges::find_if(parent->children(), [&](const auto& n) {
      return op.url.is_empty()
                 ? n->is_folder() && n->GetTitle() == op.title
                 : n->is_url() && n->url() == op.url;
    });
    const bool exists = same != parent->children().end();
    if (op.url.is_empty()) {
      bookmark_nodes_[index] =
          exists ? same->get()
                 : model->AddFolder(parent, parent->children().size(),
                                    op.title);
      continue;
    }
    if (exists) {
      ++item->skipped;
    } else {
      model->AddURL(parent, parent->children().size(), op.title, op.url,
                    nullptr, op.added);
    }
    ++item->done;
    ++written;
  }
  model->EndExtensiveChanges();
  Changed();
  if (next_bookmark_op_ < bookmark_ops_.size()) {
    base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Importer::WriteBookmarkBatch,
                                  weak_factory_.GetWeakPtr()));
    return;
  }
  writing_bookmarks_ = false;
  if (source_.firefox) {
    MaybeFinishFirefox();
  } else {
    FinishItem(*item);
  }
}

void Importer::AddFirefoxBookmarks(
    const std::vector<user_data_importer::ImportedBookmarkEntry>& bookmarks) {
  if (!running_ || !FindItem("bookmarks")) {
    return;
  }
  // Each entry names its folders from the top: "toolbar", then its own.
  // The bookmarks menu has no name of its own, so its entries sit at the
  // top of "Imported from Firefox".
  std::map<std::vector<std::u16string>, int> folders;
  auto folder_for = [&](const std::vector<std::u16string>& path) {
    int parent = -1;
    std::vector<std::u16string> prefix;
    for (const std::u16string& name : path) {
      prefix.push_back(name);
      auto [it, added] = folders.try_emplace(prefix, 0);
      if (added) {
        bookmark_ops_.push_back({.parent = parent, .title = name});
        it->second = static_cast<int>(bookmark_ops_.size()) - 1;
      }
      parent = it->second;
    }
    return parent;
  };
  for (const auto& bookmark : bookmarks) {
    if (!bookmark.is_folder && !bookmark.url.is_valid()) {
      continue;
    }
    const int parent = folder_for(bookmark.path);
    if (bookmark.is_folder) {
      std::vector<std::u16string> path = bookmark.path;
      path.push_back(bookmark.title);
      folder_for(path);
    } else {
      bookmark_ops_.push_back({.parent = parent,
                               .title = bookmark.title,
                               .url = bookmark.url,
                               .added = bookmark.creation_time});
    }
  }
  if (!writing_bookmarks_) {
    writing_bookmarks_ = true;
    WriteBookmarkBatch();
  }
}

// History ------------------------------------------------------------------

void Importer::OnHistoryRead(
    base::expected<history::URLRows, std::string> rows) {
  Item* item = FindItem("history");
  if (!running_ || !item) {
    return;
  }
  if (!rows.has_value()) {
    FinishItem(*item, rows.error());
    return;
  }
  item->total = static_cast<int>(rows->size());
  if (rows->empty()) {
    FinishItem(*item);
    return;
  }
  // OS_MIGRATION_IMPORTED is Chromium's source for history brought over
  // from another browser on the device.
  AddHistory(*rows, history::SOURCE_OS_MIGRATION_IMPORTED);
}

void Importer::AddHistory(const history::URLRows& rows,
                          history::VisitSource source) {
  if (!running_ || !FindItem("history")) {
    return;
  }
  for (size_t start = 0; start < rows.size(); start += kHistoryBatch) {
    const size_t end = std::min(rows.size(), start + kHistoryBatch);
    history_batches_.emplace_back(
        history::URLRows(rows.begin() + start, rows.begin() + end), source);
  }
  if (!writing_history_) {
    WriteHistoryBatch();
  }
}

void Importer::WriteHistoryBatch() {
  if (!running_ || !profile_ || history_batches_.empty()) {
    return;
  }
  writing_history_ = true;
  auto [rows, source] = std::move(history_batches_.front());
  history_batches_.pop_front();
  HistoryServiceFactory::GetForProfile(profile_,
                                       ServiceAccessType::EXPLICIT_ACCESS)
      ->ScheduleDBTask(
          FROM_HERE,
          std::make_unique<AddHistoryTask>(
              std::move(rows), source,
              base::BindOnce(&Importer::OnHistoryBatchWritten,
                             weak_factory_.GetWeakPtr())),
          &history_tasks_);
}

void Importer::OnHistoryBatchWritten(int added, int skipped) {
  Item* item = FindItem("history");
  if (!running_ || !item) {
    return;
  }
  item->done += added + skipped;
  item->skipped += skipped;
  Changed();
  if (!history_batches_.empty()) {
    WriteHistoryBatch();
    return;
  }
  writing_history_ = false;
  if (source_.firefox) {
    MaybeFinishFirefox();
  } else {
    FinishItem(*item);
  }
}

// Search engine --------------------------------------------------------------

void Importer::OnSearchEngineRead(
    base::expected<std::unique_ptr<TemplateURLData>, std::string> engine) {
  Item* item = FindItem("search_engine");
  if (!running_ || !item || !profile_) {
    return;
  }
  if (!engine.has_value()) {
    FinishItem(*item, engine.error());
    return;
  }
  if (!*engine) {
    // The other browser never left its built-in default: nothing to bring.
    item->total = 0;
    FinishItem(*item);
    return;
  }
  item->total = 1;
  pending_engine_ = std::move(*engine);
  TemplateURLService* service =
      TemplateURLServiceFactory::GetForProfile(profile_);
  if (!service->loaded()) {
    template_urls_loaded_ = service->RegisterOnLoadedCallback(base::BindOnce(
        &Importer::SetSearchEngine, weak_factory_.GetWeakPtr()));
    service->Load();
    return;
  }
  SetSearchEngine();
}

void Importer::SetSearchEngine() {
  Item* item = FindItem("search_engine");
  if (!running_ || !item || !profile_ || !pending_engine_) {
    return;
  }
  TemplateURLService* service =
      TemplateURLServiceFactory::GetForProfile(profile_);
  const TemplateURLData& data = *pending_engine_;
  // The same engine when jaal has it already, from Chrome's built-in list
  // (matched by its prepopulated ID) or an earlier import (by its search
  // URL), so importing again adds no second copy.
  TemplateURL* engine = nullptr;
  for (TemplateURL* candidate : service->GetTemplateURLs()) {
    if ((data.prepopulate_id > 0 &&
         candidate->prepopulate_id() == data.prepopulate_id) ||
        candidate->url() == data.url()) {
      engine = candidate;
      break;
    }
  }
  if (!engine) {
    engine = service->Add(std::make_unique<TemplateURL>(data));
  }
  pending_engine_.reset();
  if (!engine) {
    FinishItem(*item, "not_added");
    return;
  }
  if (service->GetDefaultSearchProvider() == engine) {
    ++item->skipped;
  } else if (!service->CanMakeDefault(engine)) {
    // A policy or an extension owns the default.
    FinishItem(*item, "managed");
    return;
  } else {
    service->SetUserSelectedDefaultSearchProvider(engine);
  }
  search_engine_ = base::UTF16ToUTF8(engine->short_name());
  item->done = 1;
  FinishItem(*item);
}

// Arc's sidebar ---------------------------------------------------------------

void Importer::OnSidebarRead(
    base::expected<base::DictValue, std::string> sidebar) {
  Item* item = FindItem("sidebar");
  if (!running_ || !item) {
    return;
  }
  if (!sidebar.has_value()) {
    FinishItem(*item, sidebar.error());
    return;
  }
  const base::ListValue* spaces = sidebar->FindList("spaces");
  item->done = spaces ? static_cast<int>(spaces->size()) : 0;
  sidebar_ = std::move(*sidebar);
  FinishItem(*item);
}

// Firefox and Zen --------------------------------------------------------------

void Importer::StartFirefox() {
  // Bookmarks, history and passwords share the utility process. A session
  // file is independent and can still be read if places.sqlite is locked or
  // missing.
  for (Item& item : items_) {
    if (item.name == "bookmarks" || item.name == "history" ||
        item.name == "passwords") {
      item.state = "running";
    }
  }
  Changed();
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, kFileTraits,
      base::BindOnce(&CopyFirefoxProfile, source_.profile_dir,
                     FindItem("bookmarks") || FindItem("history"),
                     FindItem("passwords") != nullptr),
      base::BindOnce(&Importer::OnFirefoxCopied, weak_factory_.GetWeakPtr()));
}

void Importer::OnFirefoxCopied(
    std::pair<std::unique_ptr<base::ScopedTempDir>,
              base::expected<import::FirefoxCounts, std::string>> copy) {
  auto& [dir, counts] = copy;
  if (!running_ || !profile_) {
    DeleteSoon(std::move(dir));
    return;
  }
  if (!counts.has_value()) {
    DeleteSoon(std::move(dir));
    for (Item& item : items_) {
      if (item.state == "running") {
        item.state = "failed";
        item.error = counts.error();
      }
    }
    Changed();
    RunNextItem();
    return;
  }
  firefox_copy_ = std::move(dir);
  uint16_t items = 0;
  if (Item* history = FindItem("history")) {
    history->total = counts->history;
    items |= user_data_importer::HISTORY;
  }
  if (Item* bookmarks = FindItem("bookmarks")) {
    bookmarks->total = counts->bookmarks;
    items |= user_data_importer::FAVORITES;
  }
  if (Item* passwords = FindItem("passwords")) {
    passwords->total = counts->passwords;
    items |= user_data_importer::PASSWORDS;
  }
  Changed();
  // Chromium's importer reads the copy, so Firefox's own folder is never
  // opened, not even for the lock file the importer takes.
  user_data_importer::SourceProfile source;
  source.importer_name = base::UTF8ToUTF16(source_.name);
  source.importer_type = user_data_importer::TYPE_FIREFOX;
  source.source_path = firefox_copy_->GetPath();
  source.services_supported = user_data_importer::HISTORY |
                              user_data_importer::FAVORITES |
                              user_data_importer::PASSWORDS;
  // FirefoxImporter loads nss3.dll from here (NSSDecryptor) and opens the
  // copied key4.db with it.
  source.app_path = source_.nss_dir;
  // The host deletes itself when the import ends; headless, it never shows
  // Chrome's "close Firefox" dialog.
  auto* host = new ExternalProcessImporterHost();
  host->set_headless();
  host->set_observer(this);
  host->StartImportSettings(
      source, profile_, items,
      new FirefoxProfileWriter(profile_, weak_factory_.GetWeakPtr()));
}

void Importer::ImportEnded() {
  DeleteSoon(std::move(firefox_copy_));
  firefox_ended_ = true;
  MaybeFinishFirefox();
}

void Importer::MaybeFinishFirefox() {
  if (!running_ || !source_.firefox || !firefox_ended_ || writing_bookmarks_ ||
      writing_history_) {
    return;
  }
  for (Item& item : items_) {
    if (item.state == "running") {
      item.state = "done";
      item.total = item.done;
    }
  }
  Changed();
  RunNextItem();
}

void Importer::AddedFirefoxPassword() {
  Item* item = FindItem("passwords");
  if (!running_ || !item) {
    return;
  }
  ++item->done;
  Changed();
}

// Extensions ---------------------------------------------------------------

void Importer::InstallNextExtension() {
  Item* item = FindItem("extensions");
  if (!running_ || !item || !profile_) {
    return;
  }
  if (extensions_.size() == source_.extensions.size()) {
    const bool failed = item->done + item->skipped != item->total;
    item->state = failed ? "failed" : "done";
    item->error = failed ? "extension_install_failed" : "";
    Changed();
    RunNextItem();
    return;
  }
  auto entry = source_.extensions[extensions_.size()].GetDict().Clone();
  const std::string id = *entry.FindString("id");
  if (extensions::ExtensionRegistry::Get(profile_)->GetInstalledExtension(id)) {
    extensions_.Append(std::move(entry).Set("state", "already_installed"));
    ++item->skipped;
    Changed();
    base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&Importer::InstallNextExtension,
                                  weak_factory_.GetWeakPtr()));
    return;
  }
  auto install = base::MakeRefCounted<ApprovedWebStoreInstall>(
      id, profile_,
      base::BindOnce(
          [](base::WeakPtr<Importer> importer, bool success,
             const std::string& error, extensions::webstore_install::Result) {
            if (importer) {
              importer->OnExtensionInstalled(success, error);
            }
          },
          weak_factory_.GetWeakPtr()));
  install->BeginInstall();
}

void Importer::OnExtensionInstalled(bool success, const std::string& error) {
  Item* item = FindItem("extensions");
  if (!running_ || !item) {
    return;
  }
  auto entry = source_.extensions[extensions_.size()].GetDict().Clone();
  entry.Set("state", success ? "installed" : "failed");
  if (!success) {
    // Chrome's own message, such as "Download was not successful".
    entry.Set("error", error);
  }
  extensions_.Append(std::move(entry));
  if (success) {
    ++item->done;
  }
  Changed();
  // A Web Store request can fail synchronously. Start the next item on a
  // fresh task so a long list never nests calls to the installer.
  base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Importer::InstallNextExtension,
                                weak_factory_.GetWeakPtr()));
}

// Passwords ----------------------------------------------------------------

jaal_status Importer::StartPasswordsCsv(Profile* profile,
                                        const base::FilePath& path) {
  if (running_) {
    return JAAL_ERR_DENIED;
  }
  if (path.empty()) {
    return JAAL_ERR_INVALID;
  }
  Reset();
  profile_ = profile;
  passwords_csv_ = path;
  // As Chrome's own --import-passwords does (StartupPasswordsImporter).
  passwords_presenter_ =
      std::make_unique<password_manager::SavedPasswordsPresenter>(
          AffiliationServiceFactory::GetForProfile(profile),
          ProfilePasswordStoreFactory::GetForProfile(
              profile, ServiceAccessType::EXPLICIT_ACCESS),
          AccountPasswordStoreFactory::GetForProfile(
              profile, ServiceAccessType::EXPLICIT_ACCESS));
  // The saved passwords load first, so the importer can tell a duplicate
  // or a conflict from a new row.
  passwords_presenter_->Init(base::BindOnce(&Importer::OnPasswordsReady,
                                            weak_factory_.GetWeakPtr()));
  Changed();
  return JAAL_OK;
}

void Importer::OnPasswordsReady() {
  if (!running_ || !passwords_presenter_) {
    return;
  }
  password_importer_ = std::make_unique<password_manager::PasswordImporter>(
      *passwords_presenter_);
  password_importer_->Import(
      passwords_csv_, password_manager::PasswordForm::Store::kProfileStore,
      base::BindOnce(&Importer::OnPasswordsImported,
                     weak_factory_.GetWeakPtr()));
}

void Importer::OnPasswordsImported(
    const password_manager::ImportResults& results) {
  using Status = password_manager::ImportResults::Status;
  if (!running_ || !password_importer_) {
    return;
  }
  if (results.status == Status::CONFLICTS) {
    // Rows whose site and username are saved with another password: Chrome
    // asks which to replace. jaal keeps what is saved.
    passwords_kept_ = static_cast<int>(results.displayed_entries.size());
    password_importer_->ContinueImport(
        {}, base::BindOnce(&Importer::OnPasswordsImported,
                           weak_factory_.GetWeakPtr()));
    return;
  }
  std::string error;
  if (results.status == Status::SUCCESS) {
    passwords_added_ = static_cast<int>(results.number_imported);
    for (const password_manager::ImportEntry& entry :
         results.displayed_entries) {
      if (entry.status == password_manager::ImportEntry::VALID) {
        continue;
      }
      password_errors_.Append(
          base::DictValue()
              .Set("url", entry.url)
              .Set("username", entry.username)
              .Set("reason", PasswordErrorReason(entry.status)));
    }
  } else {
    error = PasswordFileError(results.status);
  }
  // Not from inside the importer's own callback.
  base::SequencedTaskRunner::GetCurrentDefault()->DeleteSoon(
      FROM_HERE, std::move(password_importer_));
  base::SequencedTaskRunner::GetCurrentDefault()->DeleteSoon(
      FROM_HERE, std::move(passwords_presenter_));
  Finish(error);
}

// Status ----------------------------------------------------------------

base::DictValue Importer::Status() const {
  if (!started_) {
    return base::DictValue().Set("state", "idle");
  }
  base::DictValue status;
  status.Set("state", running_ ? "running" : "done");
  status.Set("error", error_);
  if (!passwords_csv_.empty()) {
    status.Set("passwords_csv", passwords_csv_.AsUTF8Unsafe());
    status.Set("passwords", base::DictValue()
                                .Set("added", passwords_added_)
                                .Set("kept", passwords_kept_)
                                .Set("errors", password_errors_.Clone()));
    return status;
  }
  base::ListValue items;
  for (const Item& item : items_) {
    items.Append(base::DictValue()
                     .Set("item", item.name)
                     .Set("state", item.state)
                     .Set("done", item.done)
                     .Set("total", item.total)
                     .Set("skipped", item.skipped)
                     .Set("error", item.error));
  }
  status.Set("browser", source_.browser);
  status.Set("profile", source_.profile);
  status.Set("items", std::move(items));
  status.Set("search_engine", search_engine_);
  if (sidebar_) {
    status.Set("sidebar", sidebar_->Clone());
  }
  if (!extensions_.empty()) {
    status.Set("extensions", extensions_.Clone());
  }
  return status;
}

}  // namespace jaal
