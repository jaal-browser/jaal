# How browsers onboard and import, and what jaal can import on Windows

Researched on 2026-12-04 for jaal's first-run setup window (option A, the quiet column). The question: how do other browsers welcome a new user and bring their things over, how does each import work underneath, and what can a new Chromium browser on Windows really read today?

Where a claim comes from a source, the link is next to it. **Unconfirmed** marks what I couldn't check against a primary source or a running build.

## The short answer

1. **Since Chrome 127, Chrome on Windows encrypts cookies with app-bound encryption ("v20").** A SYSTEM service checks that the caller is Chrome's own exe before it hands back the key ([Google, 2024-07-30](https://security.googleblog.com/2024/07/improving-security-of-chrome-cookies-on.html), [caller_validation.cc](https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/elevation_service/caller_validation.cc)). Since spring 2025, saved passwords are locked the same way. Firefox's importer broke on Chrome passwords from Firefox 137 to 139 and now shows CSV export steps instead ([bug 1960560](https://bugzilla.mozilla.org/show_bug.cgi?id=1960560)). Mozilla says app-bound encryption "prevents us from importing passwords or payment methods directly" ([bug 1966771](https://bugzilla.mozilla.org/show_bug.cgi?id=1966771)). **jaal can't read Chrome's passwords, cards or cookies.** Getting past the lock takes admin rights and code that security tools flag as an infostealer ([Elastic](https://www.elastic.co/security-labs/katz-and-mouse-game), [Bitwarden's helper note](https://bitwarden.com/help/import-from-chrome.md)).
2. **Everything else in a Chromium profile is readable without the user's help:** bookmarks (JSON), history (SQLite), open and pinned tabs (the `Sessions` SNSS files), the extension list (`Preferences` and the `Extensions` folder), search engines (`Web Data`), and profile names and avatars (`Local State`).
3. **Firefox and Zen passwords can be read directly** (logins.json with key4.db), unless the user set a Primary Password. Chromium still ships this importer ([firefox_importer.cc](https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/utility/importer/firefox_importer.cc), [nss_decryptor_win.cc](https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/utility/importer/)).
4. **Chromium has no Chrome-to-Chromium importer.** Upstream Chrome on Windows only imports from Firefox, IE, legacy Edge and a bookmarks HTML file ([importer_list.cc](https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/browser/importer/importer_list.cc)). Every Chromium-based browser that imports from Chrome (Edge, Brave, Vivaldi, Opera, Arc, Dia, Helium) wrote that part itself. Brave's version is open source (MPL-2.0) and is the best map ([brave-core/utility/importer](https://github.com/brave/brave-core/tree/master/utility/importer)).
5. **Arc shuts down on 2026-12-22** ([arc.net](https://arc.net/)). Arc's spaces, folders, pinned tabs and favorites sit in a plain JSON file, `StorableSidebar.json`. Zen 1.24b (2026-10-29) turns that file into Zen spaces ([ZenMigrationUtils.sys.mjs](https://github.com/zen-browser/desktop/blob/dev/src/zen/migration/ZenMigrationUtils.sys.mjs)). Dia turns Arc's spaces into profiles and its folders into tab groups ([arc.net](https://arc.net/)). Arc users are switching browsers right now, and Arc's sidebar is the import that matters most for an Arc-style browser.

## Browser by browser

### Chrome (and Chromium upstream)

- **When:** only from Settings, at `chrome://settings/importData` ("Import bookmarks and settings"). It is a picker: pick a source, then check data types. There is no import step in Chrome's first run on Windows.
- **Sources on Windows:** Firefox (profiles from version 48 on), Internet Explorer, legacy Edge (favorites only, when its data is present), and a bookmarks HTML file. No Chromium-based browser is detected ([importer_list.cc](https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/browser/importer/importer_list.cc)). On the Mac, Safari is added.
- **Data, per source:** Firefox gives history, bookmarks, autofill form data and, outside the Mac, passwords. IE gives history, favorites and search engines. Legacy Edge gives favorites. The HTML file gives bookmarks. Cookies are never imported.
- **How it reads:**
  - The import runs in a utility process (`ServiceProcessHost::Launch`, "Profile Importer"). Results come back over Mojo in batches: `OnHistoryImportGroup`, `OnBookmarksImportGroup`, `OnPasswordFormImportReady` and the rest. An `InProcessImporterBridge` writes them into the profile ([external_process_importer_client.cc](https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/browser/importer/external_process_importer_client.cc)).
  - Firefox: history and bookmarks from `places.sqlite`, form history from `formhistory.sqlite`, and passwords from `logins.json` through `NSSDecryptor`. On Windows that loads Firefox's own `nss3.dll` to open `key4.db` ([firefox_importer.cc](https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/utility/importer/firefox_importer.cc)). Search engines come only from bookmark keywords, not from `search.json.mozlz4`.
  - Bookmark HTML parsing lives in [components/user_data_importer](https://chromium.googlesource.com/chromium/src/+/HEAD/components/user_data_importer/).
- **Password CSV:** Chrome's Password Manager imports and exports CSV (`chrome://password-manager/settings`, "Import passwords" and "Download file"). The code is in [components/password_manager/core/browser/import](https://chromium.googlesource.com/chromium/src/+/HEAD/components/password_manager/core/browser/import/): `csv_password.cc` and `password_importer.cc`. Chrome writes the columns `name,url,username,password,note`. **Unconfirmed:** I couldn't load `csv_password.cc`, so I haven't checked exactly which column names it accepts.

### Microsoft Edge

- **When:** on first run, and later from Settings > Profiles > Import browser data. Edge can also import Chrome data **on each launch**, an option often turned on during first run. Users noticed it in 2022 and 2024 and called it a surprise ([9to5Google](https://9to5google.com/2022/05/30/microsoft-edge-google-chrome-data/), [The Register](https://theregister.com/2024/01/30/microsoft_edge_tabs)). In Canary, the on-launch import covered passwords, autofill, payment info, history, cookies and open tabs ([TechRadar](https://www.techradar.com/news/microsoft-edge-wants-to-steal-you-away-from-chrome)).
- **Sources:** Chrome (stable only, according to a 2019 forum reply from the Edge team), Firefox, IE, and HTML or CSV files ([support 4533249](https://support.microsoft.com/en-us/help/4533249)).
- **How it reads Chrome's data:** closed source. **Unconfirmed:** whether Edge still imports Chrome *passwords* and *cookies* directly after app-bound encryption. Mozilla's bug 1960560 mentions Edge failing on the same Chrome profile. Edge installs its own SYSTEM elevation service, but I found nothing that says it uses that service to read Chrome's data.
- **Pattern worth taking:** one screen at first run with "Import from Chrome" already chosen and the data types under it. **Pattern to avoid:** importing again on every launch without asking each time.

### Brave

- **When:** in the Welcome tour on first run ("Import bookmarks and settings", with Import and Next), and later from `brave://settings/importData` ([community thread](https://community.brave.com/t/importing-chrome-bookmarks/37346)).
- **Sources:** Chrome, Edge, Firefox, Opera, Vivaldi and others. Brave runs its own source list next to Chromium's.
- **How it reads** (read in [brave-core](https://github.com/brave/brave-core)):
  - `utility/importer/chrome_importer.cc` handles **history** (it copies `History` and reads `urls` joined with `visits`) and **bookmarks** (the `Bookmarks` JSON, plus icons from `Favicons`). It runs in the same utility process as Chromium's importers.
  - `browser/importer/brave_password_importer.cc` copies `Login Data` and opens the copy with Chromium's `LoginDatabase` and Brave's own `os_crypt_async` encryptor. It treats "encryption service failure with partial data" as a soft result. In other words, it decrypts with the *target* browser's key path, which only works when the source used plain DPAPI (`v10`).
  - `browser/importer/extensions_import_helpers.cc` reinstalls each extension **from the Chrome Web Store by ID**, silently (no install prompt). Then it copies the extension's `LOCAL` settings store and its IndexedDB folders from the source profile. Extensions come back still signed in to their own accounts when they keep that state locally.
- **Unconfirmed:** how Brave handles Chrome's `v20` passwords today. Forum reports say passwords sometimes don't come over.

### Vivaldi

- **When:** Settings, or File > Import from Applications or Files ([help](https://help.vivaldi.com/desktop/tools/import-and-export-browser-data/)).
- **Sources:** Chrome, Edge, Brave, Opera, Firefox, Safari, and bookmark files. Data: bookmarks, history, passwords ("not possible from all browsers") and **extensions from Chromium browsers**, with the source browser closed.
- Users report empty or failed password imports, and Vivaldi's own help points to the CSV route ([forum](https://forum.vivaldi.net/topic/59955/import-passwords-from-chrome-into-vivaldi)).

### Opera

- **When:** **during installation**, silently, from the default browser. Users complain that Opera "imports everything from Chrome without asking". A moderator says the only way to avoid it is to clear the box under Options in the installer ([forum](https://forums.opera.com/post/160285)). Later imports happen from `opera://settings/importData`, and "Chrome needs to be fully closed".
- **Lesson:** silent import makes users angry. Ask first, even if the answer is one click.

### Arc (The Browser Company)

- **Onboarding:** known for its music and sound, a full-window welcome, and a step that picks a theme color for the first space. It required an Arc account until new sign-ups closed on 2026-10-22.
- **Import:** a picker from Arc menu > Import from Another Browser. Sources: Chrome, Safari, Firefox, Brave, Edge, Opera, Opera GX and Vivaldi. Data: bookmarks (they become **pinned tabs**), passwords, history and extensions. Arc's help page refused the fetch (403), so these details come from search snippets of [resources.arc.net](https://resources.arc.net/hc/en-us/articles/19335089616791). **Unconfirmed:** passwords on Windows. Bitwarden lists direct import from Arc as macOS-only ([Bitwarden](https://bitwarden.com/help/import-from-chrome.md)).
- **Its own data:** Arc is a Chromium profile (`User Data/Default` with the usual files), plus `StorableSidebar.json` **in the folder above `User Data`** ([ZenProfileMigrators.sys.mjs](https://github.com/zen-browser/desktop/blob/dev/src/zen/migration/ZenProfileMigrators.sys.mjs)). On Windows, Arc is an MSIX package, and Firefox finds it by the folder prefix `TheBrowserCompany.Arc_` ([ChromeMigrationUtils.sys.mjs](https://searchfox.org/mozilla-central/source/browser/components/migration/ChromeMigrationUtils.sys.mjs)). The usual path is `%LOCALAPPDATA%\Packages\TheBrowserCompany.Arc_ttt1ap7aakyb4\LocalCache\Local\Arc\`. **Unconfirmed:** the exact Windows file location, which I took from a user's crash report that names `StorableWindows.json` in that folder.
- **The sidebar file, as Zen reads it** ([ZenMigrationUtils.sys.mjs](https://github.com/zen-browser/desktop/blob/dev/src/zen/migration/ZenMigrationUtils.sys.mjs)):
  - `sidebar.containers` is a flat list that alternates key and value ("Arc stores Swift dictionaries as flat arrays"). Use the `global` container and skip `littleBrowser`.
  - In the container, `items` are keyed by id, `topAppsContainerIDs` are the favorites, and `spaces` are the spaces.
  - An item's `data` is a `tab` (`savedURL`, `savedTitle`, with `item.title` as the user's rename), a `list` (a folder, titled by `item.title`) or a `splitView`. Children are found through `childrenIds`.
  - A space has `title`, `profile` (`custom._0.directoryBasename`, else `Default`) and `containerIDs`. The pinned container is the one tagged `"pinned"`.
  - Its icon is `customInfo.iconType.emoji_v2`. Its look is `customInfo.windowTheme.background.single._0.style.color._0` plus `modifiers` (intensity, noise, and an overlay: grain, sand, denim or tweed).
  - Zen keeps only http, https, file and ftp URLs. It skips the unpinned (Today) tabs.
- **Shutdown:** on 2026-12-22, Arc stops working on macOS and Windows. Account data is deleted within 30 days. "To keep your data, export it from Arc or import it into Dia" ([arc.net](https://arc.net/)). The local files stay on disk until the user uninstalls Arc. **Uninstalling an MSIX app deletes its `Packages\...\LocalCache` folder**, sidebar file included (standard MSIX behavior, not tested with Arc). jaal's import should work on a stopped Arc as long as the files are there.

### Dia (The Browser Company)

- **Import:** offered during sign-up, and later from the app menu > Import from another browser. From Arc, "Dia brings over your passwords, history, tabs, Profiles, Folders, bookmarks, and extensions, on both macOS and Windows". **Spaces become Profiles**, Folders become nestable Tab Groups, Pinned Tabs and Favorites keep their custom names, and Air Traffic Control rules become Link Rules ([arc.net](https://arc.net/)). Dia also imports profiles from Chrome ([AlternativeTo, 2026-08](https://alternativeto.net/news/2026/8/dia-browser-lets-you-swipe-between-profiles-and-import-from-arc-and-chrome/)).
- **Unconfirmed:** how Dia reads Arc's passwords on Windows. They come from the same company, so a shared key or account path is likely, and no third party can use it.
- **Dia as a source:** it is a Chromium profile, but "its pinned tabs are kept in an encrypted database and cannot be imported" (comment in Zen's `DiaProfileMigrator`).

### Zen (Firefox-based)

- **Onboarding:** a welcome flow on first launch with an "Import data from another browser" step, followed by the look and workspaces. It uses Firefox's migration wizard underneath ([SupaSidebar guide](https://supasidebar.com/blog/how-to-migrate-from-arc-step-by-step-2026)).
- **Zen 1.24b (2026-10-29)** adds **"Import Spaces and Profiles from Arc and Dia"** ([LinuxCompatible](https://www.linuxcompatible.org/story/zen-browser-124b-adds-arc-migration-shareable-boosts-and-firefox-159/)). In [ZenProfileMigrators.sys.mjs](https://github.com/zen-browser/desktop/blob/dev/src/zen/migration/ZenProfileMigrators.sys.mjs), Zen's `ArcProfileMigrator` extends Firefox's own Arc migrator, drops its bookmarks resource and adds a `ZEN_SPACES` resource built from `StorableSidebar.json`. That is the mapping described in the Arc section:
  - Arc spaces become Zen spaces, with their name, emoji and theme colors.
  - Pinned tabs and folders become pinned tabs and folders. Folders start collapsed, and anything deeper than 5 levels is flattened.
  - Favorites become Essentials.
  - Arc profiles become Firefox containers.
  - Tabs come back unloaded.
- **Zen's own data, for jaal to import from:**
  - Zen is a Firefox profile under `%APPDATA%\zen`, listed in `profiles.ini`. **Unconfirmed:** the folder name on Windows.
  - Its spaces live in the session store: `ZenSessionStore`, with `aWinData.spaces` and `activeZenSpace`. Each tab carries a `zen-workspace-id` attribute, and Essentials are tabs marked `zen-essential` ([ZenSpaceManager.mjs](https://github.com/zen-browser/desktop/blob/dev/src/zen/spaces/ZenSpaceManager.mjs)).
  - The session store is Firefox's `sessionstore.jsonlz4`, LZ4 with the `mozLz40\0` header. **Unconfirmed:** whether Zen keeps spaces in that file or in a separate Zen session file.
- **Firefox's migrator, which Zen inherits:**
  - Chrome-family browsers give bookmarks, history, passwords (where it can decrypt them), payment methods (off for Chrome and Edge on Windows since Firefox 139), form data and **extensions**. For extensions, it lists `<profile>/Extensions/<id>/<version>/manifest.json` and maps each Chrome ID to an add-on on addons.mozilla.org ([ChromeMigrationUtils.sys.mjs](https://searchfox.org/mozilla-central/source/browser/components/migration/ChromeMigrationUtils.sys.mjs)).
  - Chrome passwords on Windows go through `ChromeWindowsLoginCrypto`. It reads `os_crypt.encrypted_key` from `Local State`, strips the `DPAPI` prefix, unwraps the key with DPAPI, then decrypts `v10` values with AES-256-GCM. It doesn't recognize `v20`, which is why the wizard now walks the user through a CSV export ([bug 1960560](https://bugzilla.mozilla.org/show_bug.cgi?id=1960560)).
  - File importers take passwords from CSV or TSV, and bookmarks from HTML or JSON ([FileMigrators.sys.mjs](https://searchfox.org/mozilla-central/source/browser/components/migration/FileMigrators.sys.mjs)).
  - It reads the last-used profile from `profile.last_used` in Local State.

### Helium (ungoogled Chromium)

- **Onboarding:** its own setup page instead of Chromium's first run, shown until the profile finishes it ([Greptile summary of the repo](https://www.greptile.com/grepository/imputnet/helium/docs/helium-core-browser-behavior), a secondary source). The setup covers:
  - **consent for Helium's services:** a profile that hasn't finished setup can't use service-backed features;
  - **search engine choice:** DuckDuckGo comes first, and the list is shown in random order "so position is not a product ranking";
  - **browser data import;**
  - **default browser:** with a "don't ask again" choice;
  - **profile name and optional extensions.**
- **Import:** "Arc imports saved links and sidebar structure into the bookmark model. Zen provides Firefox-shaped history and favorites. Passwords and autofill data are not advertised" on those paths (same source). Helium turns Arc's sidebar into *bookmarks*, not tabs.
- **Unconfirmed:** the full source list and how Helium reads Chrome profiles. The Greptile page was cut off partway, and I didn't read Helium's patches.

## What a new Chromium browser on Windows can read

"Without help" means jaal reads the file as the same Windows user, with no prompt. Most of these files are open while the other browser runs. Copy a file before reading it, as Brave does (`ScopedCopyFile`), or ask the user to close the browser, as Vivaldi and Opera do.

| Data | Where (Chromium profile) | jaal can read it | Notes |
|---|---|---|---|
| Profile list, names, avatars | `User Data\Local State` → `profile.info_cache` (`name`, `avatar_icon`, `gaia_picture_file_name`, `active_time`, `user_name`) and `profile.last_used` | Yes | Google profile photos are files in the profile folder. Default avatars are Chrome's built-in set, so jaal draws its own stand-ins |
| Bookmarks | `<profile>\Bookmarks` (JSON) | Yes | Bookmarks bar, other and mobile, with folders |
| History | `<profile>\History` (SQLite: `urls`, `visits`) | Yes, from a copy | Chrome holds the file open, so copy it first |
| Favicons | `<profile>\Favicons` (SQLite) | Yes, from a copy | So imported rows show real icons |
| Open and pinned tabs, tab groups | `<profile>\Sessions\Session_*` and `Tabs_*` (SNSS command logs) | Yes | jaal *is* Chromium, so its own session-restore parser in [components/sessions](https://chromium.googlesource.com/chromium/src/+/HEAD/components/sessions/core/) reads these. **Unconfirmed:** whether recent Chrome encrypts session files on Windows. I didn't test this |
| Search engines | `<profile>\Web Data` (SQLite `keywords`) and `Preferences` (`default_search_provider_data`) | Yes | So jaal can preselect the engine the user had |
| Extensions | `<profile>\Preferences` / `Secure Preferences` (`extensions.settings`) and `<profile>\Extensions\<id>\<version>\manifest.json` | Yes, the list | Reinstall each from the Web Store by ID, as Brave does. Copy the `Local Extension Settings\<id>` LevelDB and IndexedDB so extensions keep their state. Firefox add-ons can't come over, so show their names |
| Settings | `<profile>\Preferences` (home page, startup pages, zoom, downloads folder) | Yes | Only take what maps cleanly |
| Autofill addresses | `<profile>\Web Data` (`addresses` tables) | Yes, as far as I know | **Unconfirmed:** whether addresses are encrypted. Cards are |
| Saved passwords | `<profile>\Login Data` (SQLite, `password_value`) | **Chrome: no** (`v20`, app-bound, since 2025). **Others: only if they still use plain DPAPI (`v10`)** | `v10`: the key is `os_crypt.encrypted_key` in Local State, a DPAPI blob any process running as the user can unwrap. Which of Edge, Brave, Vivaldi, Opera and Arc have switched to app-bound is **unconfirmed** for each. Check the prefix at import time ([bug 1966771](https://bugzilla.mozilla.org/show_bug.cgi?id=1966771)) |
| Payment cards | `<profile>\Web Data` (encrypted) | Chrome: no. Others: same as passwords | Firefox stopped offering Chrome cards on Windows |
| Cookies and sign-ins | `<profile>\Network\Cookies` (`v20` in Chrome since 127) | **No** | The user signs in to sites again. No browser does this cleanly today, and the ways around it are infostealer techniques |
| Passwords via file | The user exports a CSV from the other browser's password settings | Yes, with the user's help | Chrome asks for Windows Hello or a PIN before exporting. The file holds every password in plain text, so delete it after import |
| Firefox and Zen passwords | `logins.json` + `key4.db` | Yes, unless a Primary Password is set | If one is set, ask the user for it. Chromium's `NSSDecryptor` loads Firefox's `nss3.dll`, so Firefox or Zen must be installed. Zen's `nss3.dll` (Zen 161 and Zen Twilight) works with that loader: checked on 2026-12-06 with fixture profiles. It exports `PK11SDR_EncryptWithMechanism` but not the older `PK11SDR_Encrypt` |
| Firefox and Zen history, bookmarks | `places.sqlite` | Yes | Chromium's `FirefoxImporter` handles it |
| Firefox and Zen open tabs, Zen spaces | `sessionstore.jsonlz4` / `sessionstore-backups\recovery.jsonlz4` | Yes | Needs an LZ4 block decoder; jaal has to write this part |
| Arc spaces, folders, pinned tabs, favorites | `StorableSidebar.json` | Yes | Plain JSON. The rest of Arc is a normal Chromium profile |

**Getting past app-bound encryption.** Possible, but not for jaal. Bitwarden's desktop app ships `bitwarden_chromium_import_helper.exe`, which EDR tools flag and UAC asks to elevate. Bitwarden tells admins to let it run as administrator ([Bitwarden](https://bitwarden.com/help/import-from-chrome.md)). Every other known route uses an elevated process, COM hijacking or a debugger attached to Chrome, the same steps infostealers take ([Elastic](https://www.elastic.co/security-labs/katz-and-mouse-game)). A browser that does this at first run would teach users to click through a UAC prompt to hand over their passwords, and antivirus would flag jaal. The CSV route is slower and honest.

## Finding installed browsers and profiles on Windows

1. **Registered browsers:** list the subkeys of `HKLM\SOFTWARE\Clients\StartMenuInternet` and `HKCU\SOFTWARE\Clients\StartMenuInternet`. Each one has a display name, an icon (`DefaultIcon`) and `shell\open\command`. Each subkey is named after the browser's exe ([Microsoft](https://learn.microsoft.com/en-us/windows/win32/shell/start-menu-reg)). `SOFTWARE\RegisteredApplications` gives the same set by capability name ([Microsoft](https://learn.microsoft.com/en-us/windows/win32/shell/default-programs)). Use this to name browsers and show their icons. Don't use it to find data: MSIX apps like Arc may not appear, and portable builds never do.
2. **Known data folders** (the reliable signal): check that each exists and has a `Local State`.
   - Chrome: `%LOCALAPPDATA%\Google\Chrome\User Data` (Beta, Dev and Canary each have their own folder)
   - Edge: `%LOCALAPPDATA%\Microsoft\Edge\User Data`
   - Brave: `%LOCALAPPDATA%\BraveSoftware\Brave-Browser\User Data`
   - Vivaldi: `%LOCALAPPDATA%\Vivaldi\User Data`
   - Opera: `%APPDATA%\Opera Software\Opera Stable` (a single profile, with no `User Data` level)
   - Arc: `%LOCALAPPDATA%\Packages\TheBrowserCompany.Arc_*\LocalCache\Local\Arc\User Data`
   - Dia: **Unconfirmed**
   - Helium: **Unconfirmed**
   - Firefox: `%APPDATA%\Mozilla\Firefox\profiles.ini`
   - Zen: `%APPDATA%\zen\profiles.ini` (**unconfirmed**)
   - Chromium's own `chrome/common/chrome_paths_win.cc` and Firefox's `ChromeMigrationUtils` keep the same kind of table.
3. **Profiles:** in a Chromium `Local State`, `profile.info_cache` maps folder names (`Default`, `Profile 1` and so on) to the profile's name, avatar, Google account email (`user_name`), `active_time` and whether it is signed in. `profile.last_used` gives the one to preselect. Firefox and Zen keep theirs in `profiles.ini` (`Name`, `Path`, `Default=1`) and `installs.ini`.
4. **"Used last":** pick the most recent of `active_time`, the profile folder's change time and the `History` file's change time. Zen also looks at the sidebar file's time for Arc.
5. **The default browser:** `HKCU\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice` → `ProgId`. Show it first and preselect it.

## Patterns worth copying

- **Choose for the user, and show what comes over before it starts:** Edge and Brave open on a ready selection with the data types listed. Firefox's new wizard also shows counts per type after the import.
- **Spaces stay spaces.** Zen keeps Arc's spaces, with their names, emoji and colors. Dia turns them into profiles. Helium flattens them into bookmarks, which loses what the user built.
- **Extensions are reinstalled, not copied.** Brave installs from the Web Store by ID and copies each extension's local storage, so extensions keep their settings. Firefox can only map an extension to its Firefox version.
- **Passwords that can't be read get guided steps, not a dead end.** Firefox 139 added numbered steps for the CSV export.
- **Random order for search engines.** Helium shuffles the list so position doesn't push one engine. jaal isn't bound by the EU choice-screen rules, which apply to gatekeepers, but the same fairness costs nothing.
- **Never import silently.** Opera's install-time import and Edge's import-on-every-launch both made users angry.

## Recommendation for jaal

### v1: what, from where, how

| Source | Bookmarks | History | Open and pinned tabs | Spaces | Extensions | Search engine | Passwords |
|---|---|---|---|---|---|---|---|
| Chrome, Edge, Brave, Vivaldi, Opera, Helium | Read `Bookmarks` | Copy and read `History` | Parse `Sessions` with Chromium's own code | Chrome profiles can become spaces (the user's choice) | Reinstall from the Web Store + copy local settings | Read `Web Data` | `v10`: read directly. `v20` (Chrome): guided CSV |
| Arc | Same as Chrome | Same | `StorableSidebar.json` pinned tree + Favorites; Today tabs from `Sessions` | **Arc spaces → jaal spaces** (name, emoji, colors), folders → folders, Favorites → favorites | Same as Chrome | Same | Check the prefix, else CSV |
| Firefox, Zen | `places.sqlite` (Chromium's importer) | Same | `sessionstore.jsonlz4` | Zen spaces → jaal spaces, Essentials → favorites | List names only; can't install | `search.json.mozlz4`, or ask | `logins.json` + `key4.db` directly; ask for the Primary Password if one is set |
| A file | Bookmarks HTML (Chromium's parser) | | | | | | Password CSV (Chromium's importer) |

Not in v1: cookies and sign-ins (impossible), payment cards (locked in Chrome; take them only from `v10` sources, later), Safari (Mac port), Dia's pinned tabs (encrypted).

Defaults: preselect the default browser's last-used profile, with bookmarks, history, open and pinned tabs, extensions and spaces checked. Import once and never again on its own. Run it in the background while the user picks a look, and show counts as it goes.

### What jaal reuses from Chromium

- `chrome/browser/importer` and `chrome/utility/importer`: the utility-process importer host, `ImporterList`, `FirefoxImporter` with `NSSDecryptor`, `BookmarksFileImporter`, `ProfileWriter`, and `InProcessImporterBridge` for writing into the profile.
- `components/password_manager/core/browser/import`: CSV password import, already wired into the password store.
- `components/sessions`: the SNSS command reader that restores sessions, run on another browser's files.
- `history::HistoryService::AddPagesWithDetails` and `bookmarks::BookmarkModel` for writing history and bookmarks, as `ProfileWriter` does.
- `extensions::WebstoreInstallWithPrompt`, used as Brave does, to install by ID with jaal's own single confirmation.
- `os_crypt`'s DPAPI code, to unwrap a `v10` key from another browser's Local State.

### What jaal writes

- A Chromium-family importer (bookmarks, history, favicons, search engines, extension list, `v10` passwords). Brave's `chrome_importer.cc`, `brave_password_importer.cc` and `extensions_import_helpers.cc` are the reference. They are MPL-2.0, so copied files keep their license.
- Detection: registry, known folders, `Local State` profiles with names, avatars and "used last".
- The Arc sidebar reader (`StorableSidebar.json` → spaces, folders, pinned tabs, favorites, colors), modeled on Zen's `parseArcSidebar`.
- The Firefox and Zen session reader (mozlz4 → open tabs, Zen spaces, Essentials).
- A small C API over all of this for the GPUI setup window: list sources, start, progress events with counts, cancel. Details in the engine list below.
- Opening the other browser at its password-export page. **Unconfirmed:** whether `chrome.exe chrome://password-manager/settings` opens that page when launched from outside. Chrome limits which `chrome://` URLs the command line can open. Test it, and if it doesn't work, open the browser and copy the address to the clipboard.

### What the engine must build for the setup window

1. `jaal_import_list_sources()`: installed browsers and profiles, with display name, browser icon, profile name, avatar (a file path or a built-in index), signed-in email, last-used time, rough counts (tab count from Sessions, bookmark count, history row count, extension count) and a "passwords readable" flag (`v10`, `v20` or Firefox).
2. `jaal_import_start(source, profile, items)` in a utility process, with per-type progress events (`done`/`total`) and a final summary. It must keep running after the setup window closes, and end with a toast in the browser.
3. Mapping into jaal's model: Arc and Zen spaces and Chrome profiles become jaal spaces with colors; pinned tabs and folders go to the space's pinned list; favorites and Essentials go to favorites; open tabs go to Today, unloaded; bookmarks go to a "From Chrome" folder in the Library's Saved or the bookmark model (**to decide**, since jaal has no bookmarks bar).
4. Extension reinstall from the Web Store, queued after the import, with one combined confirmation instead of one prompt per extension.
5. Password CSV import: open the source browser's export page, watch Downloads for a new `* Passwords.csv` (Chrome's file name), import it, then delete the file to the Recycle Bin and report the result.
6. Firefox and Zen password import, with a Primary Password prompt when one is set.
7. Default browser: register `RegisteredApplications` and `Capabilities` at install, then open `ms-settings:defaultapps?registeredAppUser=jaal` so Windows opens on jaal's own page. **Unconfirmed:** the exact parameter and whether Windows 11 25H2 still honors it. Microsoft documents this deep link for apps, and I didn't fetch the page.
8. A re-run entry in Settings (Import from another browser) that uses the same API.

## Couldn't confirm

- Which Chrome version first locked passwords with app-bound encryption. Firefox's failure reports start with Firefox 137 in April 2025, which matches Chrome 136, but I didn't find a Chrome note that says so.
- Whether Edge, Brave, Vivaldi, Opera or Arc have switched their own data to app-bound encryption. Check the prefix when importing.
- How Edge and Dia import Chrome or Arc passwords on Windows today.
- The exact location of Arc's files on Windows, the folders for Zen, Dia and Helium, and whether Chrome encrypts its `Sessions` files.
- The CSV column names Chrome's importer accepts, and whether the command line can open `chrome://password-manager`.
- Arc's help pages (403) and Mozilla's support pages (bot check) refused the fetch. Their content here comes from search snippets.
