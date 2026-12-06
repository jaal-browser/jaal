#ifndef JAAL_IMPORTER_H_
#define JAAL_IMPORTER_H_

#include <deque>
#include <memory>
#include <optional>
#include <string>
#include <vector>

#include "base/callback_list.h"
#include "base/files/file_path.h"
#include "base/functional/callback.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "base/task/cancelable_task_tracker.h"
#include "base/types/expected.h"
#include "base/values.h"
#include "chrome/browser/importer/importer_progress_observer.h"
#include "chrome/common/importer/profile_import.mojom.h"
#include "components/bookmarks/browser/base_bookmark_model_observer.h"
#include "components/bookmarks/browser/bookmark_model.h"
#include "components/history/core/browser/history_types.h"
#include "components/history/core/browser/url_row.h"
#include "jaal/import_sources.h"
#include "jaal/public/jaal_engine.h"
#include "mojo/public/cpp/bindings/remote.h"

class Profile;
struct TemplateURLData;

namespace base {
class ScopedTempDir;
}

namespace password_manager {
class PasswordImporter;
class SavedPasswordsPresenter;
struct ImportResults;
}  // namespace password_manager

namespace user_data_importer {
struct ImportedBookmarkEntry;
}

namespace jaal {

// The engine side of import_scan, import_start, import_passwords_csv and
// import_status (jaal_engine.h, ABI 1.12). One import runs at a time; the
// last one's status stays readable. Lives on the UI thread; reading files
// happens on the thread pool (import_sources.h).
//
// Writes go in small batches, each its own task, so progress moves in steps
// the app can draw. Importing the same source again adds nothing twice:
// bookmarks go into the same "Imported from" folder and skip what it already
// holds, and a page whose last visit history already has is skipped.
class Importer : public bookmarks::BaseBookmarkModelObserver,
                 public importer::ImporterProgressObserver {
 public:
  // `on_sources` runs when a scan is done, `on_progress` each time the
  // status changes.
  Importer(base::RepeatingClosure on_sources,
           base::RepeatingClosure on_progress);
  Importer(const Importer&) = delete;
  Importer& operator=(const Importer&) = delete;
  ~Importer() override;

  void Scan();
  // The last scan's JSON, or null before one has finished.
  const base::DictValue* sources() const {
    return sources_ ? &*sources_ : nullptr;
  }
  jaal_status Start(Profile* profile, const std::string& request);
  jaal_status StartPasswordsCsv(Profile* profile, const base::FilePath& path);
  base::DictValue Status() const;
  // An import into `profile` stops: its data has nowhere to go.
  void OnProfileWillBeDestroyed(Profile* profile);

  // Called by the Firefox import's profile writer.
  void AddFirefoxBookmarks(
      const std::vector<user_data_importer::ImportedBookmarkEntry>& bookmarks);
  void AddHistory(const history::URLRows& rows, history::VisitSource source);
  // One login went into the profile's password store.
  void AddedFirefoxPassword();

 private:
  struct Item {
    std::string name;
    std::string state = "waiting";
    int done = 0;
    int total = -1;
    // Already there from an earlier import, so not added again.
    int skipped = 0;
    std::string error;
  };

  // A folder or bookmark to add under `parent`, an earlier op's folder, or
  // the "Imported from" folder when -1.
  struct BookmarkOp {
    int parent = -1;
    std::u16string title;
    GURL url;  // Empty for a folder.
    base::Time added;
  };

  // Flattens a bookmark tree into ops, each folder before what it holds.
  static void FlattenBookmarks(const std::vector<import::Bookmark>& bookmarks,
                               int parent,
                               std::vector<BookmarkOp>& ops);

  Item* FindItem(const std::string& name);
  void Changed();
  void Reset();
  void RunNextItem();
  void FinishItem(Item& item, const std::string& error = std::string());
  void Finish(const std::string& error = std::string());

  void OnScanned(base::DictValue sources);
  // The Primary Password check, one Firefox or Zen profile at a time.
  void CheckNextKeys();
  void OnKeysCopied(std::unique_ptr<base::ScopedTempDir> copy);
  void OnKeysChecked(chrome::mojom::FirefoxKeyState state);

  void OnBookmarksRead(
      base::expected<std::vector<import::Bookmark>, std::string> bookmarks);
  void WriteBookmarkBatch();
  // The "Imported from <name>" folder: the one an earlier import of the same
  // browser made, or a new one.
  const bookmarks::BookmarkNode* ImportFolder();

  void OnHistoryRead(base::expected<history::URLRows, std::string> rows);
  void WriteHistoryBatch();
  void OnHistoryBatchWritten(int added, int skipped);

  void OnSearchEngineRead(
      base::expected<std::unique_ptr<TemplateURLData>, std::string> engine);
  void SetSearchEngine();

  void OnSidebarRead(base::expected<base::DictValue, std::string> sidebar);
  void InstallNextExtension();
  void OnExtensionInstalled(bool success, const std::string& error);

  void StartFirefox();
  void OnFirefoxCopied(
      std::pair<std::unique_ptr<base::ScopedTempDir>,
                base::expected<import::FirefoxCounts, std::string>> copy);
  // The Firefox import ends once Chromium's importer has and every batch it
  // handed over is written.
  void MaybeFinishFirefox();

  void OnPasswordsReady();
  void OnPasswordsImported(const password_manager::ImportResults& results);

  // bookmarks::BaseBookmarkModelObserver:
  void BookmarkModelLoaded(bool ids_reassigned) override;
  void BookmarkModelChanged() override {}

  // importer::ImporterProgressObserver, for the Firefox import:
  void ImportStarted() override {}
  void ImportItemStarted(user_data_importer::ImportItem item) override {}
  void ImportItemEnded(user_data_importer::ImportItem item) override {}
  void ImportEnded() override;

  base::RepeatingClosure on_sources_;
  base::RepeatingClosure on_progress_;
  bool scanning_ = false;
  std::optional<base::DictValue> sources_;
  // A finished scan whose Firefox and Zen profiles are still being checked
  // for a Primary Password; it becomes `sources_` after the last.
  std::optional<base::DictValue> pending_sources_;
  struct KeyCheck {
    std::string browser;
    std::string profile;
    base::FilePath nss_dir;
    base::FilePath profile_dir;
  };
  std::deque<KeyCheck> key_checks_;
  std::unique_ptr<base::ScopedTempDir> key_copy_;
  mojo::Remote<chrome::mojom::ProfileImport> key_checker_;

  // The current or last import.
  bool running_ = false;
  bool started_ = false;
  raw_ptr<Profile> profile_ = nullptr;
  import::Source source_;
  std::vector<Item> items_;
  std::string error_;
  std::string search_engine_;
  std::optional<base::DictValue> sidebar_;
  base::ListValue extensions_;
  base::FilePath passwords_csv_;
  int passwords_added_ = 0;
  int passwords_kept_ = 0;
  base::ListValue password_errors_;

  // Bookmarks waiting to be written, and the node each written op made.
  std::vector<BookmarkOp> bookmark_ops_;
  std::vector<raw_ptr<const bookmarks::BookmarkNode>> bookmark_nodes_;
  size_t next_bookmark_op_ = 0;
  bool writing_bookmarks_ = false;
  raw_ptr<const bookmarks::BookmarkNode> import_folder_ = nullptr;

  // History batches waiting for the history thread; one is there at a time.
  std::deque<std::pair<history::URLRows, history::VisitSource>>
      history_batches_;
  bool writing_history_ = false;
  base::CancelableTaskTracker history_tasks_;

  std::unique_ptr<TemplateURLData> pending_engine_;
  std::unique_ptr<base::ScopedTempDir> firefox_copy_;
  bool firefox_ended_ = false;
  std::unique_ptr<password_manager::SavedPasswordsPresenter>
      passwords_presenter_;
  std::unique_ptr<password_manager::PasswordImporter> password_importer_;
  base::ScopedObservation<bookmarks::BookmarkModel,
                          bookmarks::BaseBookmarkModelObserver>
      bookmark_model_observation_{this};
  base::CallbackListSubscription template_urls_loaded_;

  base::WeakPtrFactory<Importer> weak_factory_{this};
};

}  // namespace jaal

#endif  // JAAL_IMPORTER_H_
