#ifndef JAAL_IMPORT_SOURCES_H_
#define JAAL_IMPORT_SOURCES_H_

#include <memory>
#include <optional>
#include <string>
#include <vector>

#include "base/files/file_path.h"
#include "base/time/time.h"
#include "base/types/expected.h"
#include "base/values.h"
#include "components/history/core/browser/url_row.h"
#include "url/gurl.h"

struct TemplateURLData;

// Reading other browsers' data on this computer, for import_scan and
// import_start (jaal_engine.h, ABI 1.12). Everything here blocks on files and
// runs on the thread pool, never on the UI thread. Nothing here writes to
// another browser's folder: a database is copied to a temporary folder and
// the copy is opened.
namespace jaal::import {

// Why a read failed, as import_status names it for each item.
inline constexpr char kMissing[] = "missing";
// The other browser holds the file shut, as Firefox does while it runs.
inline constexpr char kLocked[] = "locked";
inline constexpr char kUnreadable[] = "unreadable";

// Where to look. JAAL_IMPORT_ROOTS replaces the user's AppData, so checks
// never read the developer's own browsers.
struct Roots {
  base::FilePath local;    // %LOCALAPPDATA%
  base::FilePath roaming;  // %APPDATA%
  // With JAAL_IMPORT_ROOTS: the contents of its UserChoice.txt. Otherwise
  // the registry's https ProgId.
  std::string default_prog_id;
  bool overridden = false;
};
Roots RootsFromEnvironment();

// The JSON import_sources answers. Each profile also carries "path", its
// absolute folder, which FindSource reads.
base::DictValue Scan(const Roots& roots);

// A profile listed by a scan, as import_start needs it.
struct Source {
  std::string browser;  // "chrome", "firefox", ...
  std::string name;     // "Chrome"
  bool firefox = false;
  std::string profile;  // the scan's "dir"
  base::FilePath profile_dir;
  // Arc's StorableSidebar.json or the selected Zen profile's session.
  base::FilePath sidebar_file;
  // Firefox and Zen: the install folder with nss3.dll, or empty.
  base::FilePath nss_dir;
  // The Web Store items the scan showed for this profile.
  base::ListValue extensions;
  std::vector<std::string> items;
};
std::optional<Source> FindSource(const base::DictValue& scan,
                                 const std::string& browser,
                                 const std::string& profile);

// A bookmark or folder read from a Chromium Bookmarks file.
struct Bookmark {
  Bookmark();
  Bookmark(const Bookmark&);
  Bookmark(Bookmark&&);
  Bookmark& operator=(Bookmark&&);
  ~Bookmark();

  std::u16string title;
  GURL url;  // Empty for a folder.
  base::Time added;
  std::vector<Bookmark> children;
};

// What goes into the "Imported from" folder: the bookmarks bar's contents,
// then the other and mobile bookmarks each as a folder, when not empty.
// Fails with kMissing, kLocked or kUnreadable, as the readers below do.
base::expected<std::vector<Bookmark>, std::string> ReadChromiumBookmarks(
    const base::FilePath& profile_dir);
int CountBookmarks(const std::vector<Bookmark>& bookmarks);

// One row per page (Chromium's `urls` table), http, https, ftp and file
// only, from a copy of the History file.
base::expected<history::URLRows, std::string> ReadChromiumHistory(
    const base::FilePath& profile_dir);

// The profile's default search engine, from Preferences, or from its Web
// Data when Preferences names it only by GUID. Null when the profile never
// chose one.
base::expected<std::unique_ptr<TemplateURLData>, std::string>
ReadChromiumSearchEngine(const base::FilePath& profile_dir);

// Arc's spaces, folders, pinned tabs and favorites, in the "sidebar" shape
// jaal_engine.h describes for import_status.
base::expected<base::DictValue, std::string> ReadArcSidebar(
    const base::FilePath& file);
// The same, from the file's contents. Exposed for the parser's own sake:
// the shape is Arc's, so it is kept in one place.
std::optional<base::DictValue> ParseArcSidebar(const base::Value& sidebar);

base::FilePath ZenSessionFile(const base::FilePath& profile_dir);
base::expected<base::DictValue, std::string> ReadZenSidebar(
    const base::FilePath& file);

// A profile's "passwords" in the scan. A Firefox or Zen profile is
// "readable" once Firefox's NSS library opened its key4.db without a
// Primary Password, and "primary_password" when one locks it.
inline constexpr char kReadable[] = "readable";
inline constexpr char kPrimaryPassword[] = "primary_password";
inline constexpr char kPasswordsUnknown[] = "unknown";

// Records what the Primary Password check found for one Firefox or Zen
// profile, and offers the "passwords" item once a profile is readable.
void SetFirefoxPasswordState(base::DictValue& scan,
                             const std::string& browser,
                             const std::string& profile,
                             const char* state);

// Copies a profile's key4.db and cert9.db into `into`, for NSS to open.
base::expected<void, std::string> CopyFirefoxKeys(
    const base::FilePath& profile_dir,
    const base::FilePath& into);

// Copies what Chromium's FirefoxImporter reads into `into`: the places and
// favicons databases when `places`, logins.json and the keys when
// `passwords`. Counts what it will bring.
struct FirefoxCounts {
  int bookmarks = -1;
  int history = -1;
  int passwords = -1;
};
base::expected<FirefoxCounts, std::string> CopyFirefoxProfile(
    const base::FilePath& profile_dir,
    const base::FilePath& into,
    bool places,
    bool passwords);

}  // namespace jaal::import

#endif  // JAAL_IMPORT_SOURCES_H_
