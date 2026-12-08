#include "jaal/import_sources.h"

#include <algorithm>
#include <cmath>
#include <map>
#include <set>
#include <utility>
#include "base/base_paths.h"
#include "base/environment.h"
#include "base/files/file_enumerator.h"
#include "base/files/file_util.h"
#include "base/files/scoped_temp_dir.h"
#include "base/json/json_reader.h"
#include "base/path_service.h"
#include "base/strings/cstring_view.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_split.h"
#include "base/strings/string_util.h"
#include "base/strings/stringprintf.h"
#include "base/strings/utf_string_conversion_utils.h"
#include "base/strings/utf_string_conversions.h"
#include "base/types/expected.h"
#include "base/types/expected_macros.h"
#include "base/uuid.h"
#include "base/version.h"
#include "build/build_config.h"
#include "components/crx_file/id_util.h"
#include "components/history/core/browser/url_row.h"
#include "components/search_engines/template_url_data.h"
#include "components/search_engines/template_url_data_util.h"
#include "extensions/common/extension_urls.h"
#include "sql/database.h"
#include "sql/statement.h"

#if BUILDFLAG(IS_WIN)
#include "base/base_paths_win.h"
#include "base/win/registry.h"
#endif

namespace jaal::import {

namespace {

// A database tag must be one sql/histograms.xml lists; this is the one
// Chromium's own browser importer uses.
constexpr sql::Database::Tag kDatabaseTag{"FirefoxImporter"};

enum class Root { kLocal, kRoaming, kPackages };

// The browsers jaal knows. A Store (MSIX) app lives under
// %LOCALAPPDATA%\Packages\<package>_<publisher hash>; `folder` is then the
// package name's start and `inside` the path within it. Arc's and Dia's
// layout and Helium's and Zen's folders were read on a Windows 11 laptop
// with them installed (folder names only).
struct Browser {
  const char* id;
  const char* name;
  Root root;
  const char* folder;
  const char* inside = "";
  bool firefox = false;
};

constexpr Browser kBrowsers[] = {
    {"chrome", "Chrome", Root::kLocal, "Google\\Chrome\\User Data"},
    {"chrome_beta", "Chrome Beta", Root::kLocal,
     "Google\\Chrome Beta\\User Data"},
    {"chrome_dev", "Chrome Dev", Root::kLocal, "Google\\Chrome Dev\\User Data"},
    {"chrome_canary", "Chrome Canary", Root::kLocal,
     "Google\\Chrome SxS\\User Data"},
    {"chromium", "Chromium", Root::kLocal, "Chromium\\User Data"},
    {"edge", "Edge", Root::kLocal, "Microsoft\\Edge\\User Data"},
    {"brave", "Brave", Root::kLocal, "BraveSoftware\\Brave-Browser\\User Data"},
    {"vivaldi", "Vivaldi", Root::kLocal, "Vivaldi\\User Data"},
    // Opera keeps one profile directly in this folder.
    {"opera", "Opera", Root::kRoaming, "Opera Software\\Opera Stable"},
    {"opera_gx", "Opera GX", Root::kRoaming, "Opera Software\\Opera GX Stable"},
    {"helium", "Helium", Root::kLocal, "imput\\Helium\\User Data"},
    {"arc", "Arc", Root::kPackages, "TheBrowserCompany.Arc_",
     "LocalCache\\Local\\Arc\\User Data"},
    {"dia", "Dia", Root::kPackages, "TheBrowserCompany.Dia_",
     "LocalCache\\Local\\Dia\\User Data"},
    {"firefox", "Firefox", Root::kRoaming, "Mozilla\\Firefox", "", true},
    {"zen", "Zen", Root::kRoaming, "zen", "", true},
};

// The https ProgId each browser registers, by its start. Arc and Dia are
// Store apps with hashed ProgIds, and Zen registers FirefoxURL-<hash> as
// Firefox does; BrowserForProgId tells those apart by the app behind them.
constexpr std::pair<const char*, const char*> kProgIds[] = {
    {"ChromeHTML", "chrome"},     {"ChromeBHTML", "chrome_beta"},
    {"ChromeDHTML", "chrome_dev"}, {"ChromeSSHTM", "chrome_canary"},
    {"ChromiumHTM", "chromium"},  {"MSEdgeHTM", "edge"},
    {"BraveHTML", "brave"},       {"VivaldiHTM", "vivaldi"},
    {"OperaGXStable", "opera_gx"}, {"OperaStable", "opera"},
    {"HeliumHTM", "helium"},      {"FirefoxURL", "firefox"},
};

double ToUnixSeconds(base::Time time) {
  return time.is_null() ? 0 : std::floor(time.InSecondsFSinceUnixEpoch());
}

double ModifiedTime(const base::FilePath& file) {
  base::File::Info info;
  return base::GetFileInfo(file, &info) ? ToUnixSeconds(info.last_modified)
                                        : 0;
}

// Why `file` can't be read: "missing", "locked" (another program, most
// often the browser itself while it runs, holds it shut) or "unreadable".
std::string WhyUnreadable(const base::FilePath& file) {
  base::File probe(file, base::File::FLAG_OPEN | base::File::FLAG_READ);
  if (probe.IsValid()) {
    // It opens but won't read through: SQLite's exclusive lock on a range.
    return kLocked;
  }
  switch (probe.error_details()) {
    case base::File::FILE_ERROR_NOT_FOUND:
      return kMissing;
    case base::File::FILE_ERROR_IN_USE:
    case base::File::FILE_ERROR_ACCESS_DENIED:
      return kLocked;
    default:
      return kUnreadable;
  }
}

base::expected<std::string, std::string> ReadText(const base::FilePath& file) {
  std::string text;
  if (!base::ReadFileToString(file, &text)) {
    return base::unexpected(WhyUnreadable(file));
  }
  return base::ok(std::move(text));
}

base::expected<base::Value, std::string> ReadJson(const base::FilePath& file) {
  ASSIGN_OR_RETURN(std::string text, ReadText(file));
  std::optional<base::Value> value =
      base::JSONReader::Read(text, base::JSON_PARSE_RFC);
  if (!value) {
    return base::unexpected(kUnreadable);
  }
  return std::move(*value);
}

// Copies an SQLite database, with its write-ahead log when it has one, so
// the other browser's own file is never opened: SQLite writes to a file it
// opens, and the other browser may hold it open.
base::expected<base::FilePath, std::string> CopyDatabase(
    const base::FilePath& file,
    const base::FilePath& into) {
  if (!base::PathExists(file)) {
    return base::unexpected(kMissing);
  }
  const base::FilePath copy = into.Append(file.BaseName());
  if (!base::CopyFile(file, copy)) {
    return base::unexpected(WhyUnreadable(file));
  }
  const base::FilePath wal_file(file.value() + FILE_PATH_LITERAL("-wal"));
  if (base::PathExists(wal_file)) {
    base::CopyFile(wal_file, base::FilePath(copy.value() +
                                            FILE_PATH_LITERAL("-wal")));
  }
  return copy;
}

// Opens a copy of `file` and hands it to `use`. Returns why it couldn't, or
// "" when `use` ran.
template <typename Use>
std::string WithCopiedDatabase(const base::FilePath& file, Use use) {
  base::ScopedTempDir temp;
  if (!temp.CreateUniqueTempDir()) {
    return kUnreadable;
  }
  base::expected<base::FilePath, std::string> copy =
      CopyDatabase(file, temp.GetPath());
  if (!copy.has_value()) {
    return copy.error();
  }
  sql::Database db(kDatabaseTag);
  if (!db.Open(*copy)) {
    return kUnreadable;
  }
  use(db);
  db.Close();
  return std::string();
}

// -1, with why in `failure` when it is given, when the file can't be read.
int64_t CountRows(const base::FilePath& file,
                  base::cstring_view query,
                  std::string* failure = nullptr) {
  int64_t count = -1;
  std::string why = WithCopiedDatabase(file, [&](sql::Database& db) {
    sql::Statement statement(db.GetUniqueStatement(query));
    if (statement.is_valid() && statement.Step()) {
      count = statement.ColumnInt64(0);
    }
  });
  if (failure) {
    *failure = why;
  }
  return count;
}

bool ImportableUrl(const GURL& url) {
  return url.is_valid() &&
         (url.SchemeIsHTTPOrHTTPS() || url.SchemeIs("ftp") ||
          url.SchemeIsFile());
}

// Chromium writes times as microseconds since 1601, in strings in JSON.
base::Time ChromiumTime(int64_t microseconds) {
  return microseconds <= 0 ? base::Time()
                           : base::Time::FromDeltaSinceWindowsEpoch(
                                 base::Microseconds(microseconds));
}

struct ChromiumPasswordCounts {
  int total = 0;
  int app_bound = 0;
  int legacy = 0;

  const char* State() const {
    if (total == 0) {
      return "none";
    }
    if (app_bound > 0) {
      return "locked";
    }
    return legacy == total ? "readable" : "unknown";
  }
};

// Setup can explain the CSV step using aggregate counts. No row data
// leaves the copy of the database.
std::optional<ChromiumPasswordCounts> CountChromiumPasswords(
    const base::FilePath& profile_dir) {
  const base::FilePath logins = profile_dir.AppendASCII("Login Data");
  if (!base::PathExists(logins)) {
    return ChromiumPasswordCounts{};
  }
  std::optional<ChromiumPasswordCounts> counts;
  WithCopiedDatabase(logins, [&](sql::Database& db) {
    sql::Statement statement(db.GetUniqueStatement(
        "SELECT COUNT(*), COUNT(CASE WHEN prefix = 'v20' THEN 1 END), "
        "COUNT(CASE WHEN prefix IN ('v10', 'v11') THEN 1 END) "
        "FROM (SELECT CAST(substr(password_value, 1, 3) AS TEXT) AS prefix "
        "FROM logins WHERE blacklisted_by_user = 0)"));
    if (statement.is_valid() && statement.Step()) {
      counts =
          ChromiumPasswordCounts{statement.ColumnInt(0), statement.ColumnInt(1),
                                 statement.ColumnInt(2)};
    }
  });
  return counts;
}

int CountChromiumBookmarks(const base::FilePath& profile_dir,
                           std::string* failure) {
  base::expected<std::vector<Bookmark>, std::string> bookmarks =
      ReadChromiumBookmarks(profile_dir);
  if (!bookmarks.has_value()) {
    *failure = bookmarks.error();
    return -1;
  }
  return CountBookmarks(*bookmarks);
}

// "locked" when the browser holds its files shut, so the setup window can
// ask the user to close it first; otherwise "". A missing file is no
// problem: the profile just has none of that kind.
std::string ProfileProblem(const std::vector<std::string>& failures) {
  return std::ranges::contains(failures, kLocked) ? kLocked : std::string();
}

// "chrome://theme/IDR_PROFILE_AVATAR_26" is Chrome's built-in avatar 26.
int AvatarIndex(const std::string* icon) {
  int index = -1;
  constexpr std::string_view kPrefix = "chrome://theme/IDR_PROFILE_AVATAR_";
  if (icon && base::StartsWith(*icon, kPrefix)) {
    base::StringToInt(std::string_view(*icon).substr(kPrefix.size()), &index);
  }
  return index;
}

base::ListValue WebStoreExtensions(const base::FilePath& profile_dir) {
  const base::FilePath root = profile_dir.AppendASCII("Extensions");
  base::FileEnumerator ids(root, false, base::FileEnumerator::DIRECTORIES);
  // File enumeration order varies. Keep the list stable for setup.
  std::map<std::string, std::string> listed;
  for (base::FilePath dir = ids.Next(); !dir.empty(); dir = ids.Next()) {
    const std::string id = dir.BaseName().AsUTF8Unsafe();
    if (!crx_file::id_util::IdIsValid(id)) {
      continue;
    }
    base::FileEnumerator versions(dir, false,
                                  base::FileEnumerator::DIRECTORIES);
    base::Version newest;
    base::FilePath newest_path;
    for (base::FilePath version_dir = versions.Next(); !version_dir.empty();
         version_dir = versions.Next()) {
      // Chromium places revisions in folders such as 1.2.3_0.
      const std::string basename = version_dir.BaseName().AsUTF8Unsafe();
      const base::Version version(basename.substr(0, basename.find('_')));
      if (version.IsValid() &&
          (!newest.IsValid() || newest < version ||
           (newest == version && newest_path < version_dir))) {
        newest = version;
        newest_path = version_dir;
      }
    }
    if (!newest.IsValid()) {
      continue;
    }
    std::string json;
    if (!base::ReadFileToStringWithMaxSize(
            newest_path.AppendASCII("manifest.json"), &json, 1024 * 1024)) {
      continue;
    }
    auto manifest = base::JSONReader::ReadDict(json, base::JSON_PARSE_RFC);
    const std::string* update =
        manifest ? manifest->FindString("update_url") : nullptr;
    if (!update ||
        GURL(*update) != extension_urls::GetDefaultWebstoreUpdateUrl()) {
      continue;
    }
    const std::string* name = manifest->FindString("name");
    std::string display_name = name && !name->empty() ? *name : id;
    if (name && base::StartsWith(*name, "__MSG_") &&
        base::EndsWith(*name, "__") && name->size() > 8) {
      const auto* locale = manifest->FindString("default_locale");
      if (locale && !locale->empty() &&
          locale->find_first_not_of(
              "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_"
              "-") == std::string::npos &&
          base::ReadFileToStringWithMaxSize(newest_path.AppendASCII("_locales")
                                                .AppendASCII(*locale)
                                                .AppendASCII("messages.json"),
                                            &json, 1024 * 1024)) {
        const auto messages =
            base::JSONReader::ReadDict(json, base::JSON_PARSE_RFC);
        const auto* message =
            messages ? messages->FindDict(name->substr(6, name->size() - 8))
                     : nullptr;
        if (const auto* label =
                message ? message->FindString("message") : nullptr;
            label && !label->empty()) {
          display_name = *label;
        }
      }
      if (display_name == *name) {
        display_name = id;
      }
    }
    listed.emplace(id, std::move(display_name));
  }
  base::ListValue result;
  for (const auto& [id, name] : listed) {
    result.Append(base::DictValue().Set("id", id).Set("name", name));
  }
  return result;
}

base::DictValue ChromiumProfile(const std::string& dir,
                                const base::FilePath& path,
                                const base::DictValue* info,
                                bool last_used) {
  auto text = [&](const char* key) {
    const std::string* value = info ? info->FindString(key) : nullptr;
    return value ? *value : std::string();
  };
  std::string avatar_file;
  if (std::string picture = text("gaia_picture_file_name"); !picture.empty()) {
    const base::FilePath file = path.AppendASCII(picture);
    if (base::PathExists(file)) {
      avatar_file = file.AsUTF8Unsafe();
    }
  }
  const double active_time =
      info ? std::floor(info->FindDouble("active_time").value_or(0)) : 0;
  std::string history_failure;
  const int64_t history =
      CountRows(path.AppendASCII("History"),
                "SELECT COUNT(*) FROM urls WHERE hidden = 0", &history_failure);
  std::string bookmarks_failure;
  const int bookmarks = CountChromiumBookmarks(path, &bookmarks_failure);
  const auto passwords = CountChromiumPasswords(path);
  return base::DictValue()
      .Set("dir", dir)
      .Set("path", path.AsUTF8Unsafe())
      .Set("name", text("name"))
      .Set("email", text("user_name"))
      .Set("avatar_file", avatar_file)
      .Set("avatar_index",
           AvatarIndex(info ? info->FindString("avatar_icon") : nullptr))
      .Set("last_used", last_used)
      .Set("last_active",
           std::max(active_time, ModifiedTime(path.AppendASCII("History"))))
      .Set("bookmarks", bookmarks)
      .Set("history", static_cast<int>(history))
      .Set("passwords", passwords ? passwords->State() : "unknown")
      .Set("password_count", passwords ? passwords->total : -1)
      .Set("app_bound_password_count", passwords ? passwords->app_bound : -1)
      .Set("webstore_extensions", WebStoreExtensions(path))
      .Set("problem", ProfileProblem({history_failure, bookmarks_failure}));
}

base::ListValue ChromiumProfiles(const base::FilePath& data_dir) {
  base::ListValue profiles;
  base::expected<base::Value, std::string> local_state =
      ReadJson(data_dir.AppendASCII("Local State"));
  const base::DictValue* cache = nullptr;
  const std::string* last_used = nullptr;
  if (local_state.has_value() && local_state->is_dict()) {
    cache = local_state->GetDict().FindDictByDottedPath("profile.info_cache");
    last_used = local_state->GetDict().FindStringByDottedPath(
        "profile.last_used");
  }
  if (cache) {
    for (const auto [dir, info] : *cache) {
      const base::FilePath path = data_dir.AppendASCII(dir);
      if (!base::DirectoryExists(path)) {
        continue;
      }
      profiles.Append(ChromiumProfile(
          dir, path, info.GetIfDict(),
          last_used ? *last_used == dir : dir == "Default"));
    }
  }
  if (profiles.empty()) {
    // Opera keeps its one profile in the data folder itself, and a browser
    // without a profile list may still have a Default folder.
    for (const char* dir : {"Default", "."}) {
      const base::FilePath path =
          std::string_view(dir) == "." ? data_dir : data_dir.AppendASCII(dir);
      if (base::PathExists(path.AppendASCII("Bookmarks")) ||
          base::PathExists(path.AppendASCII("History"))) {
        profiles.Append(ChromiumProfile(dir, path, nullptr, true));
        break;
      }
    }
  }
  return profiles;
}

// profiles.ini and installs.ini: sections of key=value lines.
std::map<std::string, std::map<std::string, std::string>> ReadIni(
    const base::FilePath& file) {
  std::map<std::string, std::map<std::string, std::string>> sections;
  std::string text;
  if (!base::ReadFileToString(file, &text)) {
    return sections;
  }
  std::string section;
  for (std::string_view line : base::SplitStringPiece(
           text, "\r\n", base::TRIM_WHITESPACE, base::SPLIT_WANT_NONEMPTY)) {
    if (line.front() == '[' && line.back() == ']') {
      section = std::string(line.substr(1, line.size() - 2));
      continue;
    }
    const size_t equals = line.find('=');
    if (equals != std::string_view::npos) {
      sections[section][std::string(line.substr(0, equals))] =
          std::string(line.substr(equals + 1));
    }
  }
  return sections;
}

#if BUILDFLAG(IS_WIN)
std::wstring ReadRegistry(HKEY root, const wchar_t* key, const wchar_t* name);
#endif

// The install folder holding Firefox's NSS library (nss3.dll), which
// Chromium's NSSDecryptor loads to read logins.json. First the install that
// last ran the profile, from its compatibility.ini; then the browser's App
// Paths entry. With JAAL_IMPORT_ROOTS only the profile's own file counts.
base::FilePath FirefoxNssDir(const base::FilePath& profile,
                             std::string_view browser,
                             bool overridden) {
#if BUILDFLAG(IS_WIN)
  auto has_nss = [](const base::FilePath& dir) {
    return !dir.empty() && dir.IsAbsolute() &&
           base::PathExists(dir.AppendASCII("nss3.dll"));
  };
  const auto ini = ReadIni(profile.AppendASCII("compatibility.ini"));
  if (auto section = ini.find("Compatibility"); section != ini.end()) {
    if (auto dir = section->second.find("LastPlatformDir");
        dir != section->second.end()) {
      const base::FilePath path = base::FilePath::FromUTF8Unsafe(dir->second);
      if (has_nss(path)) {
        return path;
      }
    }
  }
  if (overridden) {
    return base::FilePath();
  }
  const std::wstring key =
      std::wstring(L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\") +
      (browser == "zen" ? L"zen.exe" : L"firefox.exe");
  for (HKEY root : {HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE}) {
    const base::FilePath path(ReadRegistry(root, key.c_str(), L"Path"));
    if (has_nss(path)) {
      return path;
    }
  }
#endif
  return base::FilePath();
}

// The saved logins in logins.json; 0 without the file, -1 when it can't be
// read. Only the list's length is read here, nothing is decrypted.
int CountFirefoxLogins(const base::FilePath& profile) {
  const base::FilePath file = profile.AppendASCII("logins.json");
  if (!base::PathExists(file)) {
    return 0;
  }
  base::expected<base::Value, std::string> json = ReadJson(file);
  const base::ListValue* logins =
      json.has_value() && json->is_dict() ? json->GetDict().FindList("logins")
                                          : nullptr;
  return logins ? static_cast<int>(logins->size()) : -1;
}

base::ListValue FirefoxProfiles(const base::FilePath& data_dir,
                                std::string_view browser,
                                bool fixture) {
  base::ListValue profiles;
  const auto ini = ReadIni(data_dir.AppendASCII("profiles.ini"));
  // Since Firefox 67 each install picks its own profile, in installs.ini;
  // the older Default=1 is the fallback.
  std::set<std::string> install_defaults;
  for (const auto& [name, keys] : ReadIni(data_dir.AppendASCII("installs.ini"))) {
    if (auto it = keys.find("Default"); it != keys.end()) {
      install_defaults.insert(it->second);
    }
  }
  for (const auto& [name, keys] : ini) {
    if (!base::StartsWith(name, "Profile")) {
      continue;
    }
    auto value = [&](const char* key) {
      auto it = keys.find(key);
      return it == keys.end() ? std::string() : it->second;
    };
    const std::string dir = value("Path");
    if (dir.empty()) {
      continue;
    }
    const base::FilePath profile =
        base::FilePath::FromUTF8Unsafe(dir).NormalizePathSeparators();
    const bool relative = value("IsRelative") != "0";
    if ((fixture && !relative) ||
        (relative && (profile.IsAbsolute() || profile.ReferencesParent()))) {
      continue;
    }
    const base::FilePath path = relative ? data_dir.Append(profile) : profile;
    if (!base::DirectoryExists(path)) {
      continue;
    }
    const base::FilePath places = path.AppendASCII("places.sqlite");
    const bool last_used = install_defaults.empty()
                               ? value("Default") == "1"
                               : install_defaults.contains(dir);
    // Bookmarks under the toolbar, menu and other folders, and pages with
    // visits, as Chromium's FirefoxImporter brings them.
    std::string failure;
    const int64_t bookmarks = CountRows(
        places,
        "SELECT COUNT(*) FROM moz_bookmarks b JOIN moz_places h ON b.fk = h.id "
        "WHERE b.type = 1 AND h.url NOT LIKE 'place:%'",
        &failure);
    const int64_t history = CountRows(
        places, "SELECT COUNT(*) FROM moz_places WHERE visit_count > 0");
    const int logins = CountFirefoxLogins(path);
    const base::FilePath nss_dir =
        logins > 0 ? FirefoxNssDir(path, browser, fixture) : base::FilePath();
    profiles.Append(
        base::DictValue()
            .Set("dir", dir)
            .Set("path", path.AsUTF8Unsafe())
            .Set("name", value("Name"))
            .Set("email", "")
            .Set("avatar_file", "")
            .Set("avatar_index", -1)
            .Set("last_used", last_used)
            .Set("last_active", ModifiedTime(places))
            .Set("bookmarks", static_cast<int>(bookmarks))
            .Set("history", static_cast<int>(history))
            // "unknown" until the Importer asks Firefox's NSS whether a
            // Primary Password locks them (SetFirefoxPasswordState).
            .Set("passwords", logins == 0 ? "none" : "unknown")
            .Set("password_count", logins)
            .Set("nss_dir", nss_dir.AsUTF8Unsafe())
            .Set("problem", ProfileProblem({failure})));
  }
  return profiles;
}

// Every folder a browser keeps its data in. A Store app can have more than
// one package folder (another publisher build); each with data counts.
std::vector<base::FilePath> DataDirs(const Browser& browser,
                                     const Roots& roots) {
  std::vector<base::FilePath> dirs;
  switch (browser.root) {
    case Root::kLocal:
      dirs.push_back(roots.local.Append(
          base::FilePath::FromUTF8Unsafe(browser.folder)));
      break;
    case Root::kRoaming:
      dirs.push_back(roots.roaming.Append(
          base::FilePath::FromUTF8Unsafe(browser.folder)));
      break;
    case Root::kPackages: {
      base::FileEnumerator packages(
          roots.local.AppendASCII("Packages"), /*recursive=*/false,
          base::FileEnumerator::DIRECTORIES,
          base::FilePath::FromUTF8Unsafe(browser.folder).value() +
              FILE_PATH_LITERAL("*"));
      for (base::FilePath package = packages.Next(); !package.empty();
           package = packages.Next()) {
        dirs.push_back(
            package.Append(base::FilePath::FromUTF8Unsafe(browser.inside)));
      }
      std::sort(dirs.begin(), dirs.end());
      break;
    }
  }
  std::erase_if(dirs, [&](const base::FilePath& dir) {
    return !base::PathExists(dir.AppendASCII(
        browser.firefox ? "profiles.ini" : "Local State")) &&
           !base::PathExists(dir.AppendASCII("Bookmarks")) &&
           !base::DirectoryExists(dir.AppendASCII("Default"));
  });
  return dirs;
}

#if BUILDFLAG(IS_WIN)
std::wstring ReadRegistry(HKEY root, const wchar_t* key, const wchar_t* name) {
  base::win::RegKey reg;
  std::wstring value;
  if (reg.Open(root, key, KEY_QUERY_VALUE) == ERROR_SUCCESS) {
    reg.ReadValue(name, &value);
  }
  return value;
}
#endif

// The browser behind a ProgId. With JAAL_IMPORT_ROOTS only the start of the
// name counts; otherwise the registry says which app it opens, which tells
// Zen from Firefox and names the Store apps.
std::string BrowserForProgId(const std::string& prog_id, bool overridden) {
  if (prog_id.empty()) {
    return std::string();
  }
#if BUILDFLAG(IS_WIN)
  if (!overridden) {
    const std::wstring id = base::UTF8ToWide(prog_id);
    const std::wstring app = base::ToLowerASCII(ReadRegistry(
        HKEY_CLASSES_ROOT, (id + L"\\Application").c_str(), L"AppUserModelID"));
    if (app.find(L"thebrowsercompany.arc_") != std::wstring::npos) {
      return "arc";
    }
    if (app.find(L"thebrowsercompany.dia_") != std::wstring::npos) {
      return "dia";
    }
    const std::wstring command = base::ToLowerASCII(ReadRegistry(
        HKEY_CLASSES_ROOT, (id + L"\\shell\\open\\command").c_str(), L""));
    if (command.find(L"\\zen.exe") != std::wstring::npos) {
      return "zen";
    }
  }
#endif
  for (const auto& [start, browser] : kProgIds) {
    if (base::StartsWith(prog_id, start)) {
      return browser;
    }
  }
  return std::string();
}

}  // namespace

Bookmark::Bookmark() = default;
Bookmark::Bookmark(const Bookmark&) = default;
Bookmark::Bookmark(Bookmark&&) = default;
Bookmark& Bookmark::operator=(Bookmark&&) = default;
Bookmark::~Bookmark() = default;

Roots RootsFromEnvironment() {
  Roots roots;
  std::optional<std::string> override_dir =
      base::Environment::Create()->GetVar("JAAL_IMPORT_ROOTS");
  if (override_dir && !override_dir->empty()) {
    const base::FilePath dir = base::FilePath::FromUTF8Unsafe(*override_dir);
    roots.overridden = true;
    roots.local = dir.AppendASCII("Local");
    roots.roaming = dir.AppendASCII("Roaming");
    std::string prog_id;
    base::ReadFileToString(dir.AppendASCII("UserChoice.txt"), &prog_id);
    roots.default_prog_id =
        std::string(base::TrimWhitespaceASCII(prog_id, base::TRIM_ALL));
    return roots;
  }
#if BUILDFLAG(IS_WIN)
  base::PathService::Get(base::DIR_LOCAL_APP_DATA, &roots.local);
  base::PathService::Get(base::DIR_ROAMING_APP_DATA, &roots.roaming);
  // Windows 11 24H2 writes the choice to UserChoiceLatest; older builds to
  // UserChoice.
  constexpr wchar_t kAssociations[] =
      L"Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\"
      L"https\\";
  for (const wchar_t* key : {L"UserChoiceLatest", L"UserChoice"}) {
    std::wstring prog_id = ReadRegistry(
        HKEY_CURRENT_USER, (std::wstring(kAssociations) + key).c_str(),
        L"ProgId");
    if (!prog_id.empty()) {
      roots.default_prog_id = base::WideToUTF8(prog_id);
      break;
    }
  }
#endif
  return roots;
}

base::DictValue Scan(const Roots& roots) {
  base::ListValue browsers;
  const std::string default_browser =
      BrowserForProgId(roots.default_prog_id, roots.overridden);
  std::string last_used_browser;
  double latest = 0;
  for (const Browser& browser : kBrowsers) {
    for (const base::FilePath& data_dir : DataDirs(browser, roots)) {
      base::ListValue profiles =
          browser.firefox
              ? FirefoxProfiles(data_dir, browser.id, roots.overridden)
              : ChromiumProfiles(data_dir);
      if (profiles.empty()) {
        continue;
      }
      double last_active = 0;
      for (const base::Value& profile : profiles) {
        last_active = std::max(
            last_active, profile.GetDict().FindDouble("last_active").value_or(0));
      }
      if (last_active > latest) {
        latest = last_active;
        last_used_browser = browser.id;
      }
      base::ListValue items;
      items.Append("bookmarks");
      items.Append("history");
      if (!browser.firefox) {
        items.Append("search_engine");
      }
      base::FilePath sidebar;
      if (std::string_view(browser.id) == "arc") {
        sidebar = data_dir.DirName().AppendASCII("StorableSidebar.json");
        if (base::PathExists(sidebar)) {
          items.Append("sidebar");
        }
      }
      if (std::string_view(browser.id) == "zen") {
        bool has_sidebar = false;
        for (base::Value& profile : profiles) {
          auto& dict = profile.GetDict();
          const auto session = ZenSessionFile(
              base::FilePath::FromUTF8Unsafe(*dict.FindString("path")));
          if (!base::PathExists(session)) {
            continue;
          }
          has_sidebar = true;
          dict.Set("has_sidebar", true);
          if (const auto parsed = ReadZenSidebar(session); parsed.has_value()) {
            dict.Set("spaces",
                     static_cast<int>(parsed->FindList("spaces")->size()));
          }
        }
        if (has_sidebar) {
          items.Append("sidebar");
        }
      }
      base::DictValue entry = base::DictValue()
                                  .Set("id", browser.id)
                                  .Set("name", browser.name)
                                  .Set("data_dir", data_dir.AsUTF8Unsafe())
                                  .Set("default", default_browser == browser.id)
                                  .Set("last_active", last_active)
                                  .Set("items", std::move(items))
                                  .Set("profiles", std::move(profiles));
      if (!sidebar.empty()) {
        entry.Set("sidebar_file", sidebar.AsUTF8Unsafe());
      }
      browsers.Append(std::move(entry));
      // One folder per browser: a second Store package of the same app is
      // an older install, and its data is the same profile's past.
      break;
    }
  }
  return base::DictValue()
      .Set("default_browser", default_browser)
      .Set("last_used_browser", last_used_browser)
      .Set("browsers", std::move(browsers));
}

std::optional<Source> FindSource(const base::DictValue& scan,
                                 const std::string& browser,
                                 const std::string& profile) {
  const base::ListValue* browsers = scan.FindList("browsers");
  if (!browsers) {
    return std::nullopt;
  }
  for (const base::Value& entry : *browsers) {
    const base::DictValue& dict = entry.GetDict();
    if (const std::string* id = dict.FindString("id"); !id || *id != browser) {
      continue;
    }
    const base::ListValue* profiles = dict.FindList("profiles");
    if (!profiles) {
      continue;
    }
    for (const base::Value& candidate : *profiles) {
      const std::string* dir = candidate.GetDict().FindString("dir");
      const std::string* path = candidate.GetDict().FindString("path");
      if (!dir || !path || *dir != profile) {
        continue;
      }
      Source source;
      source.browser = browser;
      source.name = *dict.FindString("name");
      source.firefox = browser == "firefox" || browser == "zen";
      source.profile = profile;
      source.profile_dir = base::FilePath::FromUTF8Unsafe(*path);
      if (const std::string* sidebar = dict.FindString("sidebar_file")) {
        source.sidebar_file = base::FilePath::FromUTF8Unsafe(*sidebar);
      } else if (browser == "zen") {
        source.sidebar_file = ZenSessionFile(source.profile_dir);
      }
      if (const auto* extensions =
              candidate.GetDict().FindList("webstore_extensions")) {
        source.extensions = extensions->Clone();
        if (!extensions->empty()) {
          source.items.push_back("extensions");
        }
      }
      const std::string* passwords = candidate.GetDict().FindString("passwords");
      for (const base::Value& item : *dict.FindList("items")) {
        if (browser == "zen" && item.GetString() == "sidebar" &&
            !candidate.GetDict().FindBool("has_sidebar").value_or(false)) {
          continue;
        }
        // Only a profile whose passwords NSS can open without a Primary
        // Password brings them directly; the others take a CSV.
        if (item.GetString() == "passwords" &&
            (!passwords || *passwords != kReadable)) {
          continue;
        }
        source.items.push_back(item.GetString());
      }
      if (const std::string* nss = candidate.GetDict().FindString("nss_dir")) {
        source.nss_dir = base::FilePath::FromUTF8Unsafe(*nss);
      }
      return source;
    }
  }
  return std::nullopt;
}

namespace {

std::optional<Bookmark> BookmarkFromJson(const base::DictValue& node,
                                         int depth) {
  const std::string* type = node.FindString("type");
  const std::string* name = node.FindString("name");
  if (!type || depth > 64) {
    return std::nullopt;
  }
  Bookmark bookmark;
  bookmark.title = name ? base::UTF8ToUTF16(*name) : std::u16string();
  int64_t added = 0;
  if (const std::string* date = node.FindString("date_added")) {
    base::StringToInt64(*date, &added);
  }
  bookmark.added = ChromiumTime(added);
  if (*type == "url") {
    const std::string* url = node.FindString("url");
    bookmark.url = GURL(url ? *url : std::string());
    if (!ImportableUrl(bookmark.url)) {
      return std::nullopt;
    }
    return bookmark;
  }
  if (*type != "folder") {
    return std::nullopt;
  }
  if (const base::ListValue* children = node.FindList("children")) {
    for (const base::Value& child : *children) {
      if (child.is_dict()) {
        if (std::optional<Bookmark> converted =
                BookmarkFromJson(child.GetDict(), depth + 1)) {
          bookmark.children.push_back(std::move(*converted));
        }
      }
    }
  }
  return bookmark;
}

}  // namespace

base::expected<std::vector<Bookmark>, std::string> ReadChromiumBookmarks(
    const base::FilePath& profile_dir) {
  ASSIGN_OR_RETURN(base::Value file,
                   ReadJson(profile_dir.AppendASCII("Bookmarks")));
  const base::DictValue* roots =
      file.is_dict() ? file.GetDict().FindDict("roots") : nullptr;
  if (!roots) {
    return base::unexpected(kUnreadable);
  }
  std::vector<Bookmark> result;
  const std::pair<const char*, const char16_t*> kRoots[] = {
      {"bookmark_bar", nullptr},
      {"other", u"Other bookmarks"},
      {"synced", u"Mobile bookmarks"}};
  for (const auto& [key, fallback_title] : kRoots) {
    const base::DictValue* root = roots->FindDict(key);
    if (!root) {
      continue;
    }
    std::optional<Bookmark> folder = BookmarkFromJson(*root, 0);
    if (!folder || folder->children.empty()) {
      continue;
    }
    if (!fallback_title) {
      // The bar's contents go straight into the "Imported from" folder.
      std::ranges::move(folder->children, std::back_inserter(result));
      continue;
    }
    if (folder->title.empty()) {
      folder->title = fallback_title;
    }
    result.push_back(std::move(*folder));
  }
  return result;
}

int CountBookmarks(const std::vector<Bookmark>& bookmarks) {
  int count = 0;
  for (const Bookmark& bookmark : bookmarks) {
    count += bookmark.url.is_empty() ? CountBookmarks(bookmark.children) : 1;
  }
  return count;
}

base::expected<history::URLRows, std::string> ReadChromiumHistory(
    const base::FilePath& profile_dir) {
  history::URLRows rows;
  const std::string failure = WithCopiedDatabase(
      profile_dir.AppendASCII("History"), [&](sql::Database& db) {
        sql::Statement statement(db.GetUniqueStatement(
            "SELECT url, title, visit_count, typed_count, last_visit_time "
            "FROM urls WHERE hidden = 0 ORDER BY last_visit_time DESC"));
        while (statement.is_valid() && statement.Step()) {
          GURL url(statement.ColumnStringView(0));
          if (!ImportableUrl(url)) {
            continue;
          }
          history::URLRow row(url);
          row.set_title(statement.ColumnString16(1));
          row.set_visit_count(std::max(1, statement.ColumnInt(2)));
          row.set_typed_count(statement.ColumnInt(3));
          row.set_last_visit(ChromiumTime(statement.ColumnInt64(4)));
          rows.push_back(std::move(row));
        }
      });
  if (!failure.empty()) {
    return base::unexpected(failure);
  }
  return rows;
}

base::expected<std::unique_ptr<TemplateURLData>, std::string>
ReadChromiumSearchEngine(const base::FilePath& profile_dir) {
  auto prefs = ReadJson(profile_dir.AppendASCII("Preferences"));
  auto secure = ReadJson(profile_dir.AppendASCII("Secure Preferences"));
  auto picked_engine = [](const base::Value& value) {
    const auto* dict = value.GetIfDict();
    const auto* picked = dict ? dict->FindDictByDottedPath(
                                   "default_search_provider_data.template_url_data")
                              : nullptr;
    return picked ? TemplateURLDataFromDictionary(*picked) : nullptr;
  };
  // Chrome protects this choice in Secure Preferences. Other Chromium
  // browsers and older profiles may keep it in Preferences.
  auto data = secure.has_value() ? picked_engine(*secure) : nullptr;
  if (!data && !prefs.has_value()) {
    return base::unexpected(prefs.error());
  }
  const base::DictValue* dict = prefs.has_value() ? prefs->GetIfDict() : nullptr;
  if (!data && !dict) {
    return base::unexpected(kUnreadable);
  }
  if (!data) {
    data = picked_engine(*prefs);
  }
  // Otherwise only its GUID is in Preferences and the engine is a row of
  // Web Data's keywords table.
  const std::string* guid = dict ? dict->FindStringByDottedPath(
                                       "default_search_provider.guid")
                                 : nullptr;
  if (!data && guid && !guid->empty()) {
    const std::string failure = WithCopiedDatabase(
                       profile_dir.AppendASCII("Web Data"),
                       [&](sql::Database& db) {
                         sql::Statement statement(db.GetUniqueStatement(
                             "SELECT short_name, keyword, url, suggest_url, "
                             "favicon_url, prepopulate_id FROM keywords "
                             "WHERE sync_guid = ?"));
                         if (!statement.is_valid()) {
                           return;
                         }
                         statement.BindString(0, *guid);
                         if (!statement.Step()) {
                           return;
                         }
                         data = std::make_unique<TemplateURLData>();
                         data->SetShortName(statement.ColumnString16(0));
                         data->SetKeyword(statement.ColumnString16(1));
                         data->SetURL(statement.ColumnString(2));
                         data->suggestions_url = statement.ColumnString(3);
                         data->favicon_url = GURL(statement.ColumnString(4));
                         data->prepopulate_id = statement.ColumnInt(5);
                       });
    if (!failure.empty()) {
      return base::unexpected(failure);
    }
  }
  if (!data || data->url().empty() || data->keyword().empty()) {
    return nullptr;
  }
  // The other browser's IDs mean nothing here.
  data->id = 0;
  data->sync_guid = base::Uuid::GenerateRandomV4().AsLowercaseString();
  data->safe_for_autoreplace = false;
  return data;
}

namespace {

// Arc writes Swift dictionaries as flat lists that alternate key and value.
std::vector<std::pair<const base::Value*, const base::Value*>> Pairs(
    const base::Value* list) {
  std::vector<std::pair<const base::Value*, const base::Value*>> pairs;
  if (!list || !list->is_list()) {
    return pairs;
  }
  const base::ListValue& items = list->GetList();
  for (size_t i = 0; i + 1 < items.size(); i += 2) {
    pairs.emplace_back(&items[i], &items[i + 1]);
  }
  return pairs;
}

// Arc names a space's profile `{"default": {}}`, or
// `{"custom": {"_0": {"directoryBasename": "Profile 1"}}}` for the others.
std::string ArcProfile(const base::Value* marker) {
  if (marker && marker->is_dict()) {
    if (const std::string* dir = marker->GetDict().FindStringByDottedPath(
            "custom._0.directoryBasename");
        dir && !dir->empty()) {
      return *dir;
    }
  }
  return "Default";
}

std::optional<std::string> ArcColor(const base::Value& color) {
  if (!color.is_dict()) {
    return std::nullopt;
  }
  const base::DictValue& dict = color.GetDict();
  std::optional<double> red = dict.FindDouble("red");
  std::optional<double> green = dict.FindDouble("green");
  std::optional<double> blue = dict.FindDouble("blue");
  if (!red || !green || !blue || dict.FindDouble("alpha").value_or(1) <= 0) {
    return std::nullopt;
  }
  auto byte = [](double value) {
    return static_cast<int>(std::lround(std::clamp(value, 0.0, 1.0) * 255));
  };
  return base::StringPrintf("#%02x%02x%02x", byte(*red), byte(*green),
                            byte(*blue));
}

// Every color object under `node`, in order.
void FindColors(const base::Value& node,
                int depth,
                std::vector<const base::Value*>& found) {
  if (depth > 32) {
    return;
  }
  if (node.is_dict()) {
    if (node.GetDict().contains("red") && node.GetDict().contains("green") &&
        node.GetDict().contains("blue")) {
      found.push_back(&node);
      return;
    }
    for (const auto [key, value] : node.GetDict()) {
      FindColors(value, depth + 1, found);
    }
  } else if (node.is_list()) {
    for (const base::Value& value : node.GetList()) {
      FindColors(value, depth + 1, found);
    }
  }
}

// A space's look: its first three different colors, and Arc's intensity,
// noise and grain style when it has them.
void SetArcTheme(const base::DictValue& space, base::DictValue& out) {
  const base::Value* style = space.FindByDottedPath(
      "customInfo.windowTheme.background.single._0.style.color._0");
  std::vector<const base::Value*> candidates;
  const base::DictValue* modifiers = nullptr;
  if (style && style->is_dict()) {
    const base::DictValue& dict = style->GetDict();
    if (const base::DictValue* single =
            dict.FindDictByDottedPath("blendedSingleColor._0")) {
      if (const base::Value* color = single->Find("color")) {
        candidates.push_back(color);
      }
      modifiers = single->FindDict("modifiers");
    } else if (const base::DictValue* gradient =
                   dict.FindDictByDottedPath("blendedGradient._0")) {
      for (const char* key : {"baseColors", "overlayColors"}) {
        if (const base::ListValue* colors = gradient->FindList(key)) {
          for (const base::Value& color : *colors) {
            candidates.push_back(&color);
          }
        }
      }
      modifiers = gradient->FindDict("modifiers");
    } else {
      FindColors(*style, 0, candidates);
    }
  }
  base::ListValue colors;
  std::set<std::string> seen;
  for (const base::Value* candidate : candidates) {
    std::optional<std::string> color = ArcColor(*candidate);
    if (color && colors.size() < 3 && seen.insert(*color).second) {
      colors.Append(*color);
    }
  }
  out.Set("colors", std::move(colors));
  auto number = [&](const char* key) {
    std::optional<double> value =
        modifiers ? modifiers->FindDouble(key) : std::nullopt;
    return value ? base::Value(*value) : base::Value();
  };
  out.Set("intensity", number("intensityFactor"));
  out.Set("noise", number("noiseFactor"));
  const std::string* overlay =
      modifiers ? modifiers->FindString("overlay") : nullptr;
  const bool known_overlay =
      overlay && (*overlay == "grain" || *overlay == "sand" ||
                  *overlay == "denim" || *overlay == "tweed");
  out.Set("overlay", known_overlay ? base::Value(*overlay) : base::Value());
}

std::string ArcEmoji(const base::DictValue& space) {
  const base::DictValue* icon =
      space.FindDictByDottedPath("customInfo.iconType");
  if (!icon) {
    return std::string();
  }
  if (const std::string* emoji = icon->FindString("emoji_v2")) {
    return *emoji;
  }
  // Older Arc kept the emoji as one code point.
  if (std::optional<int> code_point = icon->FindInt("emoji");
      code_point && *code_point > 0 && *code_point <= 0x10FFFF) {
    std::string emoji;
    base::WriteUnicodeCharacter(static_cast<base_icu::UChar32>(*code_point),
                                &emoji);
    return emoji;
  }
  return std::string();
}

class ArcItems {
 public:
  explicit ArcItems(const base::Value* items) {
    for (const auto& [key, item] : Pairs(items)) {
      if (item->is_dict()) {
        if (const std::string* id = item->GetDict().FindString("id")) {
          items_[*id] = &item->GetDict();
        }
      }
    }
  }

  // The tabs and folders under `parent`, in Arc's order.
  base::ListValue Convert(const std::string& parent, int depth) const {
    base::ListValue result;
    if (depth > 32) {
      return result;
    }
    for (const base::DictValue* item : ChildrenOf(parent)) {
      const std::string* id = item->FindString("id");
      const std::string* title = item->FindString("title");
      const std::string own_title = title ? *title : std::string();
      const base::DictValue* data = item->FindDict("data");
      if (!data || !id) {
        continue;
      }
      if (const base::DictValue* tab = data->FindDict("tab")) {
        const std::string* saved_url = tab->FindString("savedURL");
        GURL url(saved_url ? base::TrimWhitespaceASCII(*saved_url,
                                                       base::TRIM_ALL)
                           : std::string_view());
        if (!ImportableUrl(url)) {
          continue;
        }
        const std::string* saved_title = tab->FindString("savedTitle");
        const std::string page_title = saved_title ? *saved_title : "";
        result.Append(
            base::DictValue()
                .Set("kind", "tab")
                .Set("title", own_title.empty() ? page_title : own_title)
                .Set("url", url.spec())
                .Set("renamed", !own_title.empty() && own_title != page_title));
      } else if (data->FindDict("list")) {
        base::ListValue children = Convert(*id, depth + 1);
        if (!children.empty()) {
          result.Append(base::DictValue()
                            .Set("kind", "folder")
                            .Set("title", own_title)
                            .Set("items", std::move(children)));
        }
      } else if (data->FindDict("splitView")) {
        // A split view's tabs come back as tabs side by side in the list.
        for (base::Value& child : Convert(*id, depth + 1)) {
          result.Append(std::move(child));
        }
      }
    }
    return result;
  }

 private:
  std::vector<const base::DictValue*> ChildrenOf(
      const std::string& parent) const {
    std::vector<const base::DictValue*> children;
    auto it = items_.find(parent);
    if (it != items_.end()) {
      if (const base::ListValue* ids = it->second->FindList("childrenIds")) {
        for (const base::Value& id : *ids) {
          if (id.is_string()) {
            if (auto child = items_.find(id.GetString());
                child != items_.end()) {
              children.push_back(child->second);
            }
          }
        }
      }
    }
    if (children.empty()) {
      for (const auto& [id, item] : items_) {
        if (const std::string* item_parent = item->FindString("parentID");
            item_parent && *item_parent == parent) {
          children.push_back(item);
        }
      }
    }
    return children;
  }

  std::map<std::string, const base::DictValue*> items_;
};

void FlattenTabs(base::ListValue& from, base::ListValue& into) {
  for (base::Value& item : from) {
    if (*item.GetDict().FindString("kind") == "folder") {
      FlattenTabs(*item.GetDict().FindList("items"), into);
    } else {
      into.Append(std::move(item));
    }
  }
}

}  // namespace

std::optional<base::DictValue> ParseArcSidebar(const base::Value& sidebar) {
  if (!sidebar.is_dict()) {
    return std::nullopt;
  }
  base::ListValue favorites;
  base::ListValue spaces;
  // The `global` container is the main sidebar; each `littleBrowser` one is
  // a Little Arc window's, which only holds unpinned tabs.
  for (const auto& [kind, container] :
       Pairs(sidebar.GetDict().FindByDottedPath("sidebar.containers"))) {
    if (!kind->is_dict() || !kind->GetDict().contains("global") ||
        !container->is_dict()) {
      continue;
    }
    const base::DictValue& dict = container->GetDict();
    const ArcItems items(dict.Find("items"));
    for (const auto& [marker, id] : Pairs(dict.Find("topAppsContainerIDs"))) {
      if (!id->is_string()) {
        continue;
      }
      base::ListValue converted = items.Convert(id->GetString(), 0);
      base::ListValue tabs;
      FlattenTabs(converted, tabs);
      for (base::Value& tab : tabs) {
        base::DictValue favorite = std::move(tab).TakeDict();
        favorite.Remove("kind");
        favorite.Remove("renamed");
        favorite.Set("profile", ArcProfile(marker));
        favorites.Append(std::move(favorite));
      }
    }
    for (const auto& [key, space] : Pairs(dict.Find("spaces"))) {
      if (!space->is_dict()) {
        continue;
      }
      const base::DictValue& space_dict = space->GetDict();
      std::string pinned;
      for (const auto& [container_kind, container_id] :
           Pairs(space_dict.Find("containerIDs"))) {
        if (container_kind->is_string() &&
            container_kind->GetString() == "pinned" &&
            container_id->is_string()) {
          pinned = container_id->GetString();
        }
      }
      const std::string* id = space_dict.FindString("id");
      const std::string* title = space_dict.FindString("title");
      std::string space_title =
          title ? std::string(base::TrimWhitespaceASCII(*title, base::TRIM_ALL))
                : std::string();
      if (space_title.empty()) {
        space_title =
            id && *id == "thebrowser.company.defaultPersonalSpaceID"
                ? "Personal"
                : base::StringPrintf("Space %zu", spaces.size() + 1);
      }
      base::DictValue out = base::DictValue()
                                .Set("id", id ? *id : std::string())
                                .Set("title", space_title)
                                .Set("emoji", ArcEmoji(space_dict))
                                .Set("profile",
                                     ArcProfile(space_dict.Find("profile")));
      SetArcTheme(space_dict, out);
      out.Set("items", pinned.empty() ? base::ListValue()
                                      : items.Convert(pinned, 0));
      spaces.Append(std::move(out));
    }
  }
  return base::DictValue()
      .Set("favorites", std::move(favorites))
      .Set("spaces", std::move(spaces));
}

base::expected<base::DictValue, std::string> ReadArcSidebar(
    const base::FilePath& file) {
  ASSIGN_OR_RETURN(base::Value sidebar, ReadJson(file));
  std::optional<base::DictValue> parsed = ParseArcSidebar(sidebar);
  if (!parsed) {
    return base::unexpected(kUnreadable);
  }
  return std::move(*parsed);
}

void SetFirefoxPasswordState(base::DictValue& scan,
                             const std::string& browser,
                             const std::string& profile,
                             const char* state) {
  base::ListValue* browsers = scan.FindList("browsers");
  if (!browsers) {
    return;
  }
  for (base::Value& entry : *browsers) {
    base::DictValue& dict = entry.GetDict();
    const std::string* id = dict.FindString("id");
    base::ListValue* profiles = dict.FindList("profiles");
    base::ListValue* items = dict.FindList("items");
    if (!id || *id != browser || !profiles || !items) {
      continue;
    }
    for (base::Value& candidate : *profiles) {
      const std::string* dir = candidate.GetDict().FindString("dir");
      if (dir && *dir == profile) {
        candidate.GetDict().Set("passwords", state);
      }
    }
    // The browser offers "passwords", after "history", once one of its
    // profiles can bring them.
    if (std::string_view(state) == kReadable &&
        !std::ranges::contains(*items, base::Value("passwords"))) {
      auto history = std::ranges::find(*items, base::Value("history"));
      items->Insert(history == items->end() ? items->end() : history + 1,
                    base::Value("passwords"));
    }
  }
}

base::expected<void, std::string> CopyFirefoxKeys(
    const base::FilePath& profile_dir,
    const base::FilePath& into) {
  RETURN_IF_ERROR(CopyDatabase(profile_dir.AppendASCII("key4.db"), into));
  // NSS opens the certificate database next to the keys; a profile always
  // has one, but the keys are what matter.
  (void)CopyDatabase(profile_dir.AppendASCII("cert9.db"), into);
  return base::ok();
}

base::expected<FirefoxCounts, std::string> CopyFirefoxProfile(
    const base::FilePath& profile_dir,
    const base::FilePath& into,
    bool places_wanted,
    bool passwords_wanted) {
  FirefoxCounts counts;
  if (passwords_wanted) {
    // logins.json and the keys that open it, for Chromium's NSSDecryptor.
    const base::FilePath logins = profile_dir.AppendASCII("logins.json");
    if (!base::PathExists(logins)) {
      return base::unexpected(kMissing);
    }
    if (!base::CopyFile(logins, into.AppendASCII("logins.json"))) {
      return base::unexpected(WhyUnreadable(logins));
    }
    RETURN_IF_ERROR(CopyFirefoxKeys(profile_dir, into));
    counts.passwords = CountFirefoxLogins(into);
  }
  if (!places_wanted) {
    return counts;
  }
  ASSIGN_OR_RETURN(base::FilePath places,
                   CopyDatabase(profile_dir.AppendASCII("places.sqlite"), into));
  // Favicons are a nicety: the import goes on without them.
  (void)CopyDatabase(profile_dir.AppendASCII("favicons.sqlite"), into);
  // What Chromium's FirefoxImporter will send, so progress has a total:
  // one history row per visit it keeps, and the bookmarks it keeps.
  sql::Database db(kDatabaseTag);
  if (!db.Open(places)) {
    return base::unexpected(kUnreadable);
  }
  sql::Statement visits(db.GetUniqueStatement(
      "SELECT COUNT(*) FROM moz_places h JOIN moz_historyvisits v "
      "ON h.id = v.place_id WHERE v.visit_type <= 3"));
  if (visits.is_valid() && visits.Step()) {
    counts.history = visits.ColumnInt(0);
  }
  sql::Statement bookmarks(db.GetUniqueStatement(
      "SELECT COUNT(*) FROM moz_bookmarks b JOIN moz_places h ON b.fk = h.id "
      "WHERE b.type = 1 AND h.url NOT LIKE 'place:%'"));
  if (bookmarks.is_valid() && bookmarks.Step()) {
    counts.bookmarks = bookmarks.ColumnInt(0);
  }
  return counts;
}

}  // namespace jaal::import
