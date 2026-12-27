# Helium patches and built-in uBlock Origin

**License first.** This plan copies GPL-3.0 code into jaal: Helium's patches (GPL-3.0, with ungoogled-chromium's BSD-3-Clause patches inside them) and uBlock Origin (GPL-3.0). From the first build that ships either one, jaal's distributed app is GPL-3.0, as Ardia's is. The Cargo workspace already declares `GPL-3.0-only` ([Cargo.toml](../Cargo.toml)) and the [README](../README.md) already says GPL-3.0, so the repo's license doesn't change. What changes is the earlier rule that kept Helium and uBlock Origin code out of jaal ([engine-mac.md](engine-mac.md) said "Keep Helium and uBlock Origin code out of the port"). That rule is reversed. Every binary release must offer its complete corresponding source, which for jaal is this repo at the release tag plus the Chromium commit in [chromium.lock](../engine/chromium.lock).

The developer asked for this on 2026-12-07: "I want to add patches from Helium and also make uBlock Origin built in, similar to Helium and Ardia."

What this plan settles:

- Helium 0.20.3, its Chromium 156 release, has 399 patches across helium, helium-windows and helium-macos, including the ungoogled-chromium patches it carries. jaal takes 67 (63 as they are, 4 adapted) and skips 332. Each one is listed below with its reason.
- uBlock Origin (uBO) ships as upstream's MV2 release, pinned by version and SHA-256, beside the engine. jaal loads it as a component extension in every profile, with the privileges Chrome gives component extensions taken away. It's on by default and never touches the Web Store.
- Sol workers build it in the order of [Build steps](#build-steps), each with a pass or fail check.

## Decisions for the developer

The plan assumes the recommendation in each case. Say which to change before step 1 starts.

1. **Safe Browsing stays compiled in.** Helium builds with `safe_browsing_mode=0` and carries about 5,900 changed lines across about 360 files to make that build. Those patches are the largest rot risk in the series, so jaal skips them. jaal builds without Google API keys (no `google_api_key` in [engine/args](../engine/args)), so Safe Browsing's list updates don't work today either way. uBO's default lists include its Badware risks list and the URLhaus malicious URL list, which cover part of what Safe Browsing does. Compiling Safe Browsing out can come later as its own change.
2. **Chrome's page translation stays.** ungoogled's `toggle-translation-via-switch` would remove it. Translating sends page text to Google only when the user asks for a translation.
3. **History older than 90 days is kept.** Chromium deletes visits older than 90 days and refuses to add older ones, so an imported Arc or Zen history loses its old pages. jaal takes ungoogled's `add-flag-to-disable-local-history-expiration` and `JaalMainDelegate` passes `--keep-old-history`, as Ardia does.
4. **uBO leaves Chrome's preloading on.** uBO turns off Chrome's network prediction on first run (`prefetchingDisabled: true` in its `js/background.js`), which also stops the composer from preloading its top hit. jaal's packaging flips that one default, as Ardia does. Users can still turn it on in uBO's settings.
5. **Third-party cookies are blocked by default.** Inox's `modify-default-prefs` does this, as Helium does. Some embedded sign-ins break until the user allows the site. Settings › Privacy should expose it.
6. **Fingerprinting noise is on by default.** Helium's noise patches add per-site noise to canvas, audio and the reported CPU count, on by default. Settings › Privacy should expose the switch (`helium.noise.enabled`).
7. **Sites see "Google Chrome" in user agent client hints.** Helium's `spoof-chrome-ua-brand` does this, and so does Ardia. Sites that check for Chrome stop treating jaal as unsupported.

## Patches

### Sources

| Repo | Tag | Commit | Chromium |
|---|---|---|---|
| [imputnet/helium](https://github.com/imputnet/helium) | 0.20.3 | `2f81b9cafa38a95071e20de3f9cd6b0aca6d3c65` | 156.0.8078.79 |
| [imputnet/helium-windows](https://github.com/imputnet/helium-windows) | 0.20.3.1 | `eff1545e01881a2faa6767e8be8f98298ac2f27c` | 156.0.8078.79 |
| [imputnet/helium-macos](https://github.com/imputnet/helium-macos) | 0.20.3.1 | `0c7da2ba0b61a2143adf1c6d56ccd0df6a53d0bf` | 156.0.8078.79 |

0.20.3 is the last Helium release for Chromium 156 (0.21.x is 157, 0.22.x is 158). jaal's lock is 156.0.8078.88. The copies under `C:\src\helium-ref\` match these tags: their `patches/series` files hash the same as GitHub's at each tag. Ardia's Helium integration was read at `67b84481e2b0662ff7111204a4aaf248f8f18078` (`C:\src\ardia`).

### What jaal keeps working

A patch is skipped when it would break one of these, or when it changes only Chrome UI that jaal never shows:

- The Chrome Web Store, store installs and extension updates (`check-extension-install`).
- Chrome's password manager, address and card autofill, and password import ([importer.cc](../engine/src/jaal/importer.cc), `check-import`).
- Chrome's autocomplete, which the composer drives through `AutocompleteController` ([suggestions.cc](../engine/src/jaal/suggestions.cc), `check-suggestions`, `check-address-bar`), with search suggestions on.
- Import from other browsers, which jaal does with its own importer ([import_sources.cc](../engine/src/jaal/import_sources.cc)).
- The WebAuthn backport ([webauthn-opaque-caller.patch](../engine/patches/upstream/webauthn-opaque-caller.patch), `check-webauthn`).
- Autoplay blocking from PR #76 (`block-autoplay.patch`, `check-autoplay`).
- Real favicons from `ContentFaviconDriver` ([engine.cc](../engine/src/jaal/engine.cc) `FaviconImageFor`).
- jaal's engine hooks and every patch in [engine/patches/series](../engine/patches/series).

jaal draws its own sidebar, tabs, command bar, menus and Settings in GPUI, and its browser window replaces Chrome's `BrowserView` ([browser-window-factory-hook.patch](../engine/patches/jaal/browser-window-factory-hook.patch)). So Helium's tab strip, toolbar, omnibox, frame, NTP and chrome://settings patches change nothing a jaal user sees. They are skipped. Helium's own services (onboarding consent, update server, proxied extension downloads, uBO asset mirror, bangs list, crash server) are skipped too: jaal talks to none of Helium's servers.

### What jaal doesn't take from Helium's build

- **Domain substitution** (`domain_substitution.list`, `domain_regex.list`). It rewrites Google hostnames across the source, which breaks the Web Store and extension updates unless files are exempted, as Ardia's `domsub-keep-store.txt` does. jaal doesn't run it.
- **Binary pruning** (`pruning.list`) and the patches that only exist to build after it.
- **Name substitution**, Helium's resources, icons and `chrome/VERSION` lines. jaal keeps its own branding (`branding-jaal.patch`, `app-icon-jaal.patch`).
- **Helium's downloads** (`deps.ini`: its uBO build, the onboarding page, non-free search engine data) and helium-windows' (NSIS, WinSparkle, portable Git).
- **Helium's GN flags** (`flags.gn`, `flags.windows.gn`). jaal's [args](../engine/args) stay as they are. `safe_browsing_mode=0` and `enable_mdns=false` would break decision 1 and Cast.

### Dry run on jaal's tree

Before writing this plan, the chosen subset was applied in series order to clean copies of every touched file at the locked commit (`8954d18543712dc11b97c3aca0a6e714aa2d7dcd`, 156.0.8078.88), followed by jaal's 17 patches:

- Of the 64 Helium patches in the set (the Mac patch was checked on its own and applies), 50 apply with `git apply` as they are.
- 14 apply only with fuzz (GNU `patch -F2` or `-F3`), because they were written next to flag entries or BUILD lines from patches jaal skips. Step 1's refresh rewrites them so they apply without fuzz.
- All 17 jaal patches apply on top, including PR #76's `block-autoplay.patch`.
- No chosen patch touches a file inside a nested repo (v8, BoringSSL, Skia, DevTools frontend). This matters: `apply.ts` and `check.ts` restore and read files with git in the Chromium `src` repo only. Helium's `split-clienthello`, `remove-devtools-annoyances` and `wasm-interpreter-fixes` touch nested repos, and all three are skipped.
- For comparison, the full Helium series on the same tree failed 59 patches, mostly because Helium's downloads aren't in jaal's tree and later patches build on the ones that need them.

### Conflicts with jaal's patches

- `helium/core/change-chromium-branding.patch` and [branding-jaal.patch](../engine/patches/jaal/branding-jaal.patch) both rewrite `chrome/app/theme/chromium/BRANDING`. Skipped.
- Helium's settings patches edit `chrome/browser/ui/webui/settings/settings_localized_strings_provider.cc`, which PR #76 also edits. Skipped.
- Three taken patches share a file with a jaal patch, and both apply cleanly in the planned order: `disable-privacy-sandbox` and [chrome-dll-links-jaal.patch](../engine/patches/jaal/chrome-dll-links-jaal.patch) (`chrome/BUILD.gn`), `browser-disable-profile-auto-import-on-first-run` and [browser-main-parts-hook.patch](../engine/patches/jaal/browser-main-parts-hook.patch) (`chrome/browser/chrome_browser_main.cc`), `degoogle-context-menu` and [skip-last-window-in-closed-tabs.patch](../engine/patches/jaal/skip-last-window-in-closed-tabs.patch) (`chrome/browser/ui/browser_tab_strip_model_delegate.cc`).
- `disable-privacy-sandbox` removes the `PrivacySandboxAttestationsPreloaded` folder from the build, and `WINDOWS_APP_FOLDERS` in [lib.ts](../engine/scripts/lib.ts) lists it. Step 2 removes it from that list in the same change.

### The adaptations

- `inox-patchset/modify-default-prefs.patch` is taken without five files: `password_manager.cc` (password saving stays on), `autofill_prefs.cc` (addresses and cards stay on), `profile.cc` (search suggestions stay on), `preloading_prefs.h` (preloading stays on) and `bookmark_utils.cc` (no bookmarks bar default).
- `helium/core/flags-setup.patch` is taken, and [jaal/helium-fixups.patch](#vendoring) removes its `#include "chrome/browser/channel_selection.h"`. That header comes from the skipped `add-update-channel-flag`.
- `ungoogled-chromium/disable-privacy-sandbox.patch` is taken with the `lib.ts` change above.
- `helium/core/ublock-reconfigure-defaults.patch` is rewritten as `jaal/ublock-component.patch` ([uBlock Origin](#built-in-ublock-origin)).

`ungoogled-chromium/add-flags-for-existing-switches.patch` is taken only because `flags-setup`'s `about_flags.cc` hunk is written on top of it. It just lists existing switches in chrome://flags.

## Every patch

Applies says how the patch went in the dry run: "applies" with `git apply` as it is, "refresh" needs step 1's refresh. Patch names are relative to each repo's `patches/` folder.

### Patches Helium carries from ungoogled-chromium, Inox, Iridium, Bromite, Debian, Brave and upstream

90 patches: 40 take, 2 adapt, 48 skip.

| Patch | Decision | Applies | Why |
|---|---|---|---|
| `upstream-fixes/missing-dependencies.patch` | take | applies | Missing BUILD deps and an include that later patches' code needs |
| `upstream-fixes/wasm-interpreter-fixes.patch` | skip |  | Fixes V8's DrumBrake interpreter, which jaal doesn't build |
| `inox-patchset/fix-building-without-safebrowsing.patch` | skip |  | Safe Browsing stays compiled in (decision 1) |
| `inox-patchset/disable-autofill-download-manager.patch` | take | applies | Stops sending form signatures to Google's autofill crowdsourcing server; local autofill keeps working |
| `inox-patchset/disable-update-pings.patch` | take | applies | Chromium's own updater (`chrome/updater`) has no URL; jaal updates through Velopack |
| `inox-patchset/disable-rlz.patch` | take | applies | No RLZ promotion tracking |
| `iridium-browser/safe-browsing-disable-reporting.patch` | take | applies | Safe Browsing never uploads reports or incidents |
| `ungoogled-chromium/disable-google-host-detection.patch` | take | applies | No X-Client-Data header and no Google-only request rewriting; Google stays a normal search engine for the composer |
| `ungoogled-chromium/toggle-translation-via-switch.patch` | skip |  | Keeps Chrome's page translation (decision 2) |
| `ungoogled-chromium/disable-untraceable-urls.patch` | take | applies | RLZ financial ping URLs, with disable-rlz |
| `ungoogled-chromium/disable-profile-avatar-downloading.patch` | take | applies | No avatar downloads from Google |
| `ungoogled-chromium/disable-gcm.patch` | take | applies | No Google Cloud Messaging connection. Web Push needs GCM and Google API keys, which jaal doesn't have |
| `ungoogled-chromium/disable-domain-reliability.patch` | take | applies | No domain reliability beacons to Google |
| `ungoogled-chromium/block-trk-and-subdomains.patch` | take | applies | Blocks the trk: scheme and qjz9zk hosts that other taken patches point dead URLs at |
| `ungoogled-chromium/disable-gaia.patch` | take | applies | No browser-level Google sign-in calls; signing in to Google websites is unaffected |
| `ungoogled-chromium/disable-fonts-googleapis-references.patch` | take | applies | Reader mode and internal pages stop loading fonts.googleapis.com |
| `ungoogled-chromium/disable-webstore-urls.patch` | skip |  | Breaks Web Store update checks and the store's dedicated process |
| `ungoogled-chromium/fix-learn-doubleclick-hsts.patch` | skip |  | Only needed with domain substitution, which jaal doesn't run |
| `ungoogled-chromium/disable-webrtc-log-uploader.patch` | take | applies | No WebRTC log uploads |
| `ungoogled-chromium/disable-ai.patch` | take | applies | Removes Chrome's on-device AI, Glic and actor hooks. The A6 spike found jaal's vault uses its own filler, not `ActorLoginService` ([docs/ai.md](ai.md) section 6). Checked alone on the locked tree with jaal's patches on 2026-12-07; step 1's refresh confirms it in series order |
| `ungoogled-chromium/fix-building-with-prunned-binaries.patch` | skip |  | Only needed after binary pruning, which jaal doesn't run |
| `ungoogled-chromium/disable-network-time-tracker.patch` | take | applies | No time checks against Google servers |
| `ungoogled-chromium/disable-mei-preload.patch` | skip |  | Local data, no network; keeps the MEIPreload folder package.ts expects |
| `ungoogled-chromium/fix-building-without-safebrowsing.patch` | skip |  | Safe Browsing stays compiled in (decision 1) |
| `ungoogled-chromium/remove-unused-preferences-fields.patch` | skip |  | Safe Browsing compile-out companion: 232 files, the biggest patch-rot risk in the series |
| `ungoogled-chromium/block-requests.patch` | skip |  | Blocks password affiliation and spellcheck dictionary downloads, which jaal keeps; its other targets (NTP, One Google bar) never run in jaal |
| `ungoogled-chromium/disable-privacy-sandbox.patch` | adapt | refresh | Drops the Privacy Sandbox attestation bundle; remove `PrivacySandboxAttestationsPreloaded` from `WINDOWS_APP_FOLDERS` in lib.ts in the same change |
| `ungoogled-chromium/extensions-manifestv2.patch` | take | applies | Keeps user-installed MV2 extensions loading and drops the deprecation warnings |
| `ungoogled-chromium/remove-f1-shortcut.patch` | skip |  | jaal owns shortcuts in GPUI |
| `ungoogled-chromium/move-js-optimizer-unfamiliar-sites.patch` | skip |  | Safe Browsing compile-out companion |
| `ungoogled-chromium/remove-navigation-source-param.patch` | take | applies | Removes the tracking parameter Chrome adds to searches from the omnibox |
| `ungoogled-chromium/bundle-hyphenation-patterns.patch` | skip |  | The component updater still delivers hyphenation data |
| `ungoogled-chromium/disable-tos-dialog.patch` | skip |  | jaal never shows Chrome's first-run UI |
| `bromite/disable-fetching-field-trials.patch` | take | applies | No variations seed fetch from Google |
| `ungoogled-chromium/add-ungoogled-flag-headers.patch` | take | applies | Flag tables that the taken flag patches add to |
| `inox-patchset/modify-default-prefs.patch` | adapt | applies | Takes the privacy defaults (third-party cookies blocked, hyperlink auditing off, background mode off, no alternate error pages, no payment probing, no translate offer). Leaves out the files that turn off password saving, address and card autofill, search suggestions, preloading and add the bookmarks bar |
| `inox-patchset/disable-battery-status-service.patch` | take | applies | Battery Status API off (fingerprinting) |
| `debian/disable-google-api-warning.patch` | take | applies | No "Google API keys are missing" infobar |
| `iridium-browser/updater-disable-auto-update.patch` | take | applies | Mac: Chromium's own auto-update stays off; jaal has its own updater |
| `iridium-browser/browser-disable-profile-auto-import-on-first-run.patch` | take | applies | jaal runs import itself from onboarding |
| `bromite/fingerprinting-flags-client-rects-and-measuretext.patch` | take | applies | Off-by-default fingerprinting noise flags for client rects and measureText |
| `bromite/flag-max-connections-per-host.patch` | skip |  | No jaal use |
| `ungoogled-chromium/add-components-ungoogled.patch` | take | applies | `components/ungoogled` switches that taken patches use |
| `ungoogled-chromium/add-ipv6-probing-option.patch` | take | applies | No IPv6 reachability probe to Google's DNS address |
| `ungoogled-chromium/disable-intranet-redirect-detector.patch` | take | applies | No random-hostname DNS probes |
| `ungoogled-chromium/fix-building-without-mdns-and-service-discovery.patch` | skip |  | Cast needs mDNS; jaal keeps enable_mdns |
| `ungoogled-chromium/add-flag-to-configure-extension-downloading.patch` | skip |  | Only changes CRX files downloaded outside the store; no jaal use |
| `ungoogled-chromium/add-flag-for-search-engine-collection.patch` | skip |  | No jaal use yet |
| `ungoogled-chromium/add-flag-to-disable-beforeunload.patch` | skip |  | No jaal use |
| `ungoogled-chromium/add-flag-to-force-punycode-hostnames.patch` | take | refresh | Off-by-default homograph protection a Privacy setting can expose |
| `ungoogled-chromium/add-flag-to-show-avatar-button.patch` | skip |  | Chrome's toolbar, which jaal doesn't show |
| `ungoogled-chromium/add-suggestions-url-field.patch` | skip |  | chrome://settings search engine dialog; jaal has its own Settings |
| `ungoogled-chromium/add-flag-to-hide-crashed-bubble.patch` | skip |  | Chrome infobar UI |
| `ungoogled-chromium/add-flag-to-scroll-tabs.patch` | skip |  | Chrome's tab strip |
| `ungoogled-chromium/enable-paste-and-go-new-tab-button.patch` | skip |  | Chrome's tab strip |
| `ungoogled-chromium/add-flag-for-bookmark-bar-ntp.patch` | skip |  | Chrome's bookmarks bar |
| `ungoogled-chromium/enable-menu-on-reload-button.patch` | skip |  | Chrome's toolbar |
| `ungoogled-chromium/add-flag-for-omnibox-autocomplete-filtering.patch` | skip |  | The composer picks its own providers (suggestions.cc) |
| `ungoogled-chromium/disable-dial-repeating-discovery.patch` | take | applies | No repeating SSDP discovery; Cast still discovers when opened |
| `ungoogled-chromium/remove-uneeded-ui.patch` | skip |  | Text in Chrome's WebUI pages |
| `ungoogled-chromium/add-flag-to-close-window-with-last-tab.patch` | skip |  | jaal owns window lifetime |
| `ungoogled-chromium/add-flag-to-convert-popups-to-tabs.patch` | skip |  | No jaal use |
| `ungoogled-chromium/add-flag-to-disable-local-history-expiration.patch` | take | refresh | `--keep-old-history` keeps imported history older than 90 days (decision 3) |
| `ungoogled-chromium/prepopulated-search-engines.patch` | skip |  | Keeps the @history, @tabs and @bookmarks starter pack the composer can match |
| `ungoogled-chromium/add-flag-to-clear-data-on-exit.patch` | skip |  | Would clear data when jaal unloads an idle profile (Ardia skipped Helium's equivalent for this) |
| `ungoogled-chromium/add-flag-for-close-confirmation.patch` | skip |  | jaal owns quit and close |
| `ungoogled-chromium/add-flag-for-custom-ntp.patch` | skip |  | jaal has its own new tab |
| `ungoogled-chromium/add-flag-for-tab-hover-cards.patch` | skip |  | Chrome's tab strip |
| `ungoogled-chromium/add-flag-to-hide-tab-close-buttons.patch` | skip |  | Chrome's tab strip |
| `ungoogled-chromium/add-flag-to-disable-tls-grease.patch` | skip |  | No jaal use; turning GREASE off makes jaal easier to fingerprint |
| `ungoogled-chromium/add-flag-to-change-http-accept-header.patch` | skip |  | No jaal use |
| `ungoogled-chromium/add-flag-for-disabling-link-drag.patch` | skip |  | No jaal use |
| `ungoogled-chromium/add-flag-to-hide-extensions-menu.patch` | skip |  | Chrome's toolbar |
| `ungoogled-chromium/add-flag-to-hide-fullscreen-exit-ui.patch` | skip |  | Chrome's frame |
| `ungoogled-chromium/add-flag-for-incognito-themes.patch` | skip |  | Chrome's frame |
| `ungoogled-chromium/add-flags-for-referrer-customization.patch` | take | refresh | Off-by-default referrer trimming a Privacy setting can expose |
| `ungoogled-chromium/add-flags-for-existing-switches.patch` | take | applies | Inert (lists existing switches in chrome://flags); taken because flags-setup's about_flags.cc hunk is written on top of it |
| `ungoogled-chromium/add-flag-to-reduce-system-info.patch` | take | refresh | Off-by-default: less system detail in the user agent and navigator |
| `ungoogled-chromium/add-flag-to-remove-client-hints.patch` | take | refresh | Off-by-default client hint removal |
| `ungoogled-chromium/remove-pac-size-limit.patch` | skip |  | No jaal use |
| `ungoogled-chromium/enable-certificate-transparency-and-add-flag.patch` | take | refresh | Turns on Certificate Transparency enforcement, which unbranded Chromium leaves off |
| `ungoogled-chromium/add-flag-to-spoof-webgl-renderer-info.patch` | take | refresh | Off-by-default generic WebGL renderer strings |
| `ungoogled-chromium/add-flag-to-increase-incognito-storage-quota.patch` | take | refresh | Private windows can't be detected by their storage quota |
| `ungoogled-chromium/add-credits.patch` | take | applies | ungoogled-chromium's license in chrome://credits |
| `ungoogled-chromium/disable-ai-search-shortcuts.patch` | take | applies | Removes the @gemini and AI Mode shortcuts |
| `ungoogled-chromium/add-flag-to-hide-window-buttons.patch` | skip |  | Chrome's frame |
| `brave/chrome-importer-files.patch` | skip |  | jaal imports Chromium-family browsers, Arc and Zen itself (engine/src/jaal/importer.cc, import_sources.cc) |
| `brave/custom-importer.patch` | skip |  | Same; it also changes ImporterList and importer_type.h, which jaal's Firefox import uses |
| `brave/fix-component-content-settings-store.patch` | skip |  | uBlock Origin doesn't use chrome.contentSettings |
| `brave/tab-cycling-mru-impl.patch` | skip |  | Chrome's tab strip shortcuts; jaal owns Ctrl+Tab |

### Helium's core patches

109 patches: 20 take, 2 adapt, 87 skip.

| Patch | Decision | Applies | Why |
|---|---|---|---|
| `helium/core/add-zen-importer.patch` | skip |  | jaal's importer reads Zen already; this changes the Firefox importer jaal's password import uses |
| `helium/core/add-arc-importer.patch` | skip |  | jaal's importer reads Arc's sidebar already |
| `helium/core/disable-unsupported-importers.patch` | skip |  | Strips password import, which jaal needs |
| `helium/core/fix-building-without-safebrowsing.patch` | skip |  | Safe Browsing stays compiled in (decision 1) |
| `helium/core/services-prefs.patch` | skip |  | Helium's own services and their consent page; jaal uses none |
| `helium/core/services-schema-nag.patch` | skip |  | Helium services |
| `helium/core/override-chrome-protocol.patch` | skip |  | helium:// scheme alias |
| `helium/core/onboarding-page.patch` | skip |  | jaal has its own onboarding window |
| `helium/core/change-chromium-branding.patch` | skip |  | jaal's branding-jaal.patch owns BRANDING; the two conflict |
| `helium/core/scan-chrome-native-messaging-hosts.patch` | take | applies | Mac and Linux find native messaging hosts registered for Chrome (password manager apps); no effect on Windows |
| `helium/core/search/restore-google.patch` | skip |  | Edits Helium's non-free search engine data, which jaal doesn't download |
| `helium/core/search/engine-defaults.patch` | skip |  | Same |
| `helium/core/search/fix-search-engine-icons.patch` | skip |  | Same |
| `helium/core/search/force-eu-search-features.patch` | skip |  | Changes default search engine choice; out of scope |
| `helium/core/search/remove-description-snippet-deps.patch` | skip |  | Non-free search data |
| `helium/core/search/break-favicons.patch` | skip |  | Non-free search data |
| `helium/core/search/omnibox-default-search-icon.patch` | skip |  | Chrome's omnibox view |
| `helium/core/search/add-kagi-image-search.patch` | skip |  | Non-free search data |
| `helium/core/search/fix-brave-name.patch` | skip |  | Non-free search data |
| `helium/core/keyboard-shortcuts.patch` | skip |  | jaal owns shortcuts |
| `helium/core/update-default-browser-prefs.patch` | skip |  | jaal asks about the default browser in onboarding |
| `helium/core/add-default-browser-reject-button.patch` | skip |  | Chrome infobar |
| `helium/core/proxy-extension-downloads.patch` | skip |  | Sends Web Store downloads through Helium's proxy; jaal installs straight from Google |
| `helium/core/reenable-update-checks.patch` | skip |  | Helium services |
| `helium/core/add-native-bangs.patch` | skip |  | The composer does bangs itself; Helium's fetches its list from Helium services |
| `helium/core/disable-bookmarks-bar.patch` | skip |  | Chrome's bookmarks bar |
| `helium/core/reenable-spellcheck-downloads.patch` | skip |  | Helium services |
| `helium/core/prefer-https-by-default.patch` | take | applies | HTTPS-First balanced mode on by default |
| `helium/core/enable-tab-hover-cards.patch` | skip |  | Chrome's tab strip |
| `helium/core/memory-saving-by-default.patch` | skip |  | jaal owns tab unloading (discarded-tab-is-unloaded.patch) |
| `helium/core/disable-history-clusters.patch` | take | applies | No Journeys clustering; the Library has its own History |
| `helium/core/unbreak-chromium-link.patch` | skip |  | A link on Chrome's About page |
| `helium/core/update-credits.patch` | skip |  | Credits for Helium's onboarding assets, which jaal doesn't ship |
| `helium/core/disable-user-education-nags.patch` | take | applies | No in-product help promos; one already crashed without a BrowserView (address-promo-without-browser-view.patch) |
| `helium/core/replace-default-profile-name.patch` | skip |  | jaal names profiles per space |
| `helium/core/disable-live-caption-completely.patch` | skip |  | Keeps Live Caption, an accessibility feature |
| `helium/core/spoof-extension-downloader-platform.patch` | skip |  | Depends on Helium's extension proxy |
| `helium/core/spoof-chrome-ua-brand.patch` | take | applies | UA client hints say Google Chrome, as Helium and Ardia do; sites that check for Chrome stop treating jaal as unsupported |
| `helium/core/add-helium-versioning.patch` | skip |  | Helium's version scheme |
| `helium/core/degoogle-context-menu.patch` | take | applies | Removes Lens and Google-only entries from the page context menu |
| `helium/core/fix-tab-sync-unreached-error.patch` | take | applies | Saved tab groups stop logging an error when sync can't run |
| `helium/core/fix-instance-id-stuck.patch` | take | applies | Instance ID requests no longer hang with GCM disabled |
| `helium/core/flags-setup.patch` | adapt | applies | Helium's flag tables that the noise and network patches add to. jaal/helium-fixups.patch drops its include of channel_selection.h, which comes from the skipped add-update-channel-flag |
| `helium/core/add-low-power-framerate-flag.patch` | skip |  | No jaal use |
| `helium/core/bookmark-open-all-confirmation-flag.patch` | skip |  | Chrome's bookmarks UI |
| `helium/core/add-update-channel-flag.patch` | skip |  | Helium updater |
| `helium/core/add-updater-preference.patch` | skip |  | Helium services |
| `helium/core/add-middle-click-autoscroll-flag.patch` | skip |  | No jaal use |
| `helium/core/exclude-irrelevant-flags.patch` | skip |  | Hides flags in chrome://flags; 647 lines of rot for no user effect |
| `helium/core/disable-outdated-build-detector.patch` | take | applies | No "outdated build" detection; Velopack updates jaal |
| `helium/core/remove-dead-toolbar-actions.patch` | skip |  | Chrome's toolbar |
| `helium/core/add-component-l10n-support.patch` | skip |  | For uBO packed into resource paks; jaal loads it from disk, and this patch broke uBO's strings when Ardia did that |
| `helium/core/add-component-managed-schema-support.patch` | skip |  | For Helium's packed uBO |
| `helium/core/prioritize-platform-policy-loading.patch` | skip |  | For Helium's packed uBO |
| `helium/core/ublock-setup-sources.patch` | skip |  | Packs Helium's uBO into the build; jaal ships upstream uBO beside the engine |
| `helium/core/ublock-install-as-component.patch` | skip |  | Same |
| `helium/core/ublock-reconfigure-defaults.patch` | adapt | rewritten | Rewritten as jaal/ublock-component.patch: the same checks, keyed to jaal's hook instead of Helium's id |
| `helium/core/ublock-helium-services.patch` | skip |  | Routes filter lists through Helium services |
| `helium/core/ublock-dns-uncloaking.patch` | skip |  | Needs a uBO build that calls chrome.dns; upstream's Chromium build never sets canUncloakCnames |
| `helium/core/clean-omnibox-suggestions.patch` | skip |  | Removes omnibox pedals; the composer filters results itself |
| `helium/core/increase-incognito-storage-quota.patch` | take | refresh | With the ungoogled quota flag |
| `helium/core/noise/core.patch` | take | refresh | Per-site fingerprinting noise (canvas, audio, hardware concurrency); Settings › Privacy owns the switch |
| `helium/core/noise/canvas.patch` | take | refresh | Canvas noise |
| `helium/core/noise/audio.patch` | take | refresh | Audio noise |
| `helium/core/noise/hardware-concurrency.patch` | take | refresh | Hardware concurrency noise |
| `helium/core/network/disable-ech-flag.patch` | skip |  | A flag to turn ECH off; no jaal use |
| `helium/core/network/global-privacy-control-pref.patch` | take | applies | Global Privacy Control pref, off by default, for Settings › Privacy |
| `helium/core/network/quic-v2-flag.patch` | skip |  | No jaal use |
| `helium/core/network/split-clienthello.patch` | skip |  | Patches BoringSSL for censorship circumvention; no jaal use |
| `helium/core/network/dns-providers.patch` | take | applies | More Secure DNS providers for Settings › Privacy |
| `helium/core/network/ignore-system-proxy-server-flag.patch` | skip |  | No jaal use |
| `helium/core/reduce-accept-language-headers.patch` | take | applies | Sends one Accept-Language value |
| `helium/core/disable-ad-topics-and-etc.patch` | take | applies | Topics, FLEDGE and ad measurement APIs off |
| `helium/core/infinite-tab-freezing.patch` | skip |  | jaal owns background tab state |
| `helium/core/disable-touch-ui.patch` | skip |  | Chrome's Views UI |
| `helium/core/open-new-tabs-next-to-active-tab-option.patch` | skip |  | jaal puts new tabs at the top |
| `helium/core/disable-update-toast.patch` | skip |  | Chrome's Views UI |
| `helium/core/disable-fedcm-bubble.patch` | skip |  | FedCM prompts need checking in jaal's window first |
| `helium/core/webrtc-default-handling-policy.patch` | take | applies | WebRTC uses only the default public interface, so pages can't read local IPs |
| `helium/core/browser-window-context-menu.patch` | skip |  | Chrome's frame |
| `helium/core/disable-ntp-footer.patch` | skip |  | Chrome's NTP |
| `helium/core/tab-cycling-mru.patch` | skip |  | Chrome's tab strip |
| `helium/core/component-updates.patch` | skip |  | Helium services |
| `helium/core/fixups-component-setup.patch` | skip |  | Helium's Web Store fix-up extension; jaal's store installs already pass check-extension-install |
| `helium/core/fixups-chrome-webstore-script.patch` | skip |  | Same |
| `helium/core/hibernate-tab-context-menu.patch` | skip |  | Chrome's tab context menu |
| `helium/core/disable-side-panel-flyover.patch` | skip |  | Chrome's side panel |
| `helium/core/custom-profile-avatar.patch` | skip |  | jaal draws profiles |
| `helium/core/close-tabs-to-left.patch` | skip |  | Chrome's tab context menu |
| `helium/core/custom-keyboard-shortcuts.patch` | skip |  | jaal owns shortcuts |
| `helium/core/copy-url-tab-context-menu.patch` | skip |  | Chrome's tab context menu |
| `helium/core/mute-tab-context-menu.patch` | skip |  | Chrome's tab context menu |
| `helium/core/simplify-context-menu.patch` | skip |  | Page context menu layout; out of scope |
| `helium/core/disable-annoying-infobars.patch` | skip |  | Chrome infobars |
| `helium/core/enable-screenshots.patch` | skip |  | Chrome's sharing hub |
| `helium/core/enable-glow-up-features.patch` | skip |  | Chrome's Views UI |
| `helium/core/force-paste-action.patch` | skip |  | Context menu command |
| `helium/core/shift-right-click-context-menu.patch` | skip |  | No jaal use |
| `helium/core/crash-reporter-privacy-tweaks.patch` | skip |  | Helium's crash server |
| `helium/core/crash-reporting-prefs.patch` | skip |  | Helium's crash server |
| `helium/core/remove-unused-ai-resources.patch` | skip |  | Companion of disable-ai that only deletes resources; disable-ai works without it |
| `helium/core/remove-experimental-webui.patch` | skip |  | Touches omnibox code the composer relies on |
| `helium/core/rbe-nativelink-config.patch` | skip |  | Helium's remote build |
| `helium/core/disable-non-standard-auth-features.patch` | take | applies | WebOTP, Digital Credentials and email verification off; WebAuthn and passkeys unchanged |
| `helium/core/use-system-python3.patch` | skip |  | Helium's build setup |
| `helium/core/lazy-session-restore.patch` | skip |  | jaal restores through Chrome's session restore and its own unloaded state; a second lazy policy needs its own design |
| `helium/core/enable-back-to-opener.patch` | skip |  | Chrome's tab strip |
| `helium/core/ridiculous-google-compat-exceptions.patch` | skip |  | Only needed with domain substitution |
| `helium/core/disable-password-manager.patch` | skip |  | jaal uses Chrome's password manager |

### Helium sync

17 patches: 0 take, 0 adapt, 17 skip.

Skip, all 17: Helium sync vault and its extension provider (6,000+ lines); sync is outside alpha scope (docs/plan.md). history-expiration-threshold only matters with Helium sync

`helium/core/sync/engine-interface.patch`, `helium/core/sync/service-backends.patch`, `helium/core/sync/datatype-policy.patch`, `helium/core/sync/vault-format.patch`, `helium/core/sync/vault-encryption.patch`, `helium/core/sync/vault-transport.patch`, `helium/core/sync/vault-store.patch`, `helium/core/sync/loopback-server-in-memory.patch`, `helium/core/sync/history-expiration-threshold.patch`, `helium/core/sync/vault-engine-backend.patch`, `helium/core/sync/provider/api.patch`, `helium/core/sync/provider/manifest-handler.patch`, `helium/core/sync/provider/service.patch`, `helium/core/sync/provider/profile-prefs.patch`, `helium/core/sync/provider/repository.patch`, `helium/core/sync/provider/exclude-from-vault.patch`, `helium/core/sync/disable-google-backed-sync-integrations.patch`

### Helium settings pages

26 patches: 0 take, 0 adapt, 26 skip.

Skip, all 26: chrome://settings pages; jaal has its own Settings and PR #76 edits the same strings provider

`helium/settings/setup-behavior-settings-page.patch`, `helium/settings/settings-page-icons.patch`, `helium/settings/move-search-suggest.patch`, `helium/settings/remove-autofill.patch`, `helium/settings/remove-profile-page-sections.patch`, `helium/settings/fix-page-names.patch`, `helium/settings/disable-safety-hub-page.patch`, `helium/settings/remove-results-help-link.patch`, `helium/settings/about-page-tweaks.patch`, `helium/settings/remove-translate-section.patch`, `helium/settings/remove-safety-hub-entry-points.patch`, `helium/settings/reenable-update-status.patch`, `helium/settings/privacy-page-tweaks.patch`, `helium/settings/fix-section-separators.patch`, `helium/settings/fix-text-on-cookies-page.patch`, `helium/settings/update-search-suggest-text.patch`, `helium/settings/fix-appearance-page.patch`, `helium/settings/reorder-settings-menu.patch`, `helium/settings/add-search-engine-button.patch`, `helium/settings/custom-profile-avatar-ui.patch`, `helium/settings/custom-keyboard-shortcuts-page.patch`, `helium/settings/clear-browsing-data-popup.patch`, `helium/settings/crash-reporting-settings.patch`, `helium/settings/helium-noise-settings.patch`, `helium/settings/network-and-security-page.patch`, `helium/settings/sync-setup-contract.patch`

### Helium UI

104 patches: 0 take, 0 adapt, 104 skip.

Skip, all 104: Chrome's Views and WebUI chrome (tab strip, toolbar, omnibox, frame, NTP); jaal draws its own UI in GPUI

`helium/ui/layout-constants.patch`, `helium/ui/layout-provider.patch`, `helium/ui/update-cr-components.patch`, `helium/ui/always-use-better-ntp.patch`, `helium/ui/clean-new-tab-page.patch`, `helium/ui/remove-toolbar-corners.patch`, `helium/ui/location-bar.patch`, `helium/ui/location-bar-page-action.patch`, `helium/ui/tabs.patch`, `helium/ui/tab-icon.patch`, `helium/ui/tab-favicon-retention.patch`, `helium/ui/tab-strip-controls.patch`, `helium/ui/toolbar.patch`, `helium/ui/remove-toolbar-dividers.patch`, `helium/ui/toolbar-window-frame-hit-test.patch`, `helium/ui/toolbar-button-prefs.patch`, `helium/ui/tab-search-in-toolbar.patch`, `helium/ui/omnibox.patch`, `helium/ui/app-menu-style.patch`, `helium/ui/app-menu-model.patch`, `helium/ui/app-menu-button.patch`, `helium/ui/remove-reading-list-from-app-menu.patch`, `helium/ui/remove-split-view-mini-toolbar.patch`, `helium/ui/split-view.patch`, `helium/ui/frame-radius-helper.patch`, `helium/ui/multi-contents-view.patch`, `helium/ui/rounded-frame-corners.patch`, `helium/ui/fix-layout-separators.patch`, `helium/ui/multi-contents-drop-target.patch`, `helium/ui/fix-customize-side-panel.patch`, `helium/ui/side-panel.patch`, `helium/ui/remove-dead-toolbar-actions.patch`, `helium/ui/remove-dead-profile-actions.patch`, `helium/ui/clean-up-installed-extension-bubble.patch`, `helium/ui/add-specific-error-for-disabled-extension-downloads.patch`, `helium/ui/selected-keyword-view.patch`, `helium/ui/bookmark-button-bg-fix.patch`, `helium/ui/restyle-ntp-tiles.patch`, `helium/ui/side-panel-webui-general.patch`, `helium/ui/side-panel-webui-customize.patch`, `helium/ui/helium-logo-icons.patch`, `helium/ui/square-ntp-monograms.patch`, `helium/ui/default-theme.patch`, `helium/ui/toast.patch`, `helium/ui/square-interstitial-buttons.patch`, `helium/ui/center-window-on-launch.patch`, `helium/ui/remove-devtools-annoyances.patch`, `helium/ui/remove-google-promotional-resources.patch`, `helium/ui/bookmarks-bar-padding.patch`, `helium/ui/profile-picker-cleanup.patch`, `helium/ui/disable-tab-group-editor-footer.patch`, `helium/ui/profile-customization-cleanup.patch`, `helium/ui/bangs-ui.patch`, `helium/ui/infobar.patch`, `helium/ui/reduce-text-button-height.patch`, `helium/ui/pwa-toolbar.patch`, `helium/ui/helium-color-mixers.patch`, `helium/ui/frame-background.patch`, `helium/ui/status-bubble.patch`, `helium/ui/clean-incognito-guest-ntp.patch`, `helium/ui/enable-fluent-scrollbar.patch`, `helium/ui/helium-color-scheme.patch`, `helium/ui/improve-flags-webui.patch`, `helium/ui/ublock-show-in-settings.patch`, `helium/ui/licenses-in-credits.patch`, `helium/ui/remove-autofill-link-to-password-manager.patch`, `helium/ui/fix-caption-button-bounds.patch`, `helium/ui/find-bar.patch`, `helium/ui/custom-keyboard-shortcuts-wiring.patch`, `helium/ui/crash-dialog.patch`, `helium/ui/crashes-webui-fixes.patch`, `helium/ui/layout/core.patch`, `helium/ui/layout/settings.patch`, `helium/ui/layout/context-menu.patch`, `helium/ui/layout/shortcuts.patch`, `helium/ui/layout/centered-address-bar.patch`, `helium/ui/layout/frame-grab-handle.patch`, `helium/ui/layout/horizontal-tabs.patch`, `helium/ui/layout/toolbar-layout.patch`, `helium/ui/layout/minimal-location-bar.patch`, `helium/ui/layout/dynamic.patch`, `helium/ui/layout/compact.patch`, `helium/ui/layout/vertical.patch`, `helium/ui/layout/toolbar-overflow.patch`, `helium/ui/layout/toolbar-actions.patch`, `helium/ui/layout/zen-mode-wiring.patch`, `helium/ui/layout/zen-caption-buttons.patch`, `helium/ui/layout/zen-mode.patch`, `helium/ui/layout/min-window-width.patch`, `helium/ui/generate-standard-qr-codes.patch`, `helium/ui/pdf-viewer.patch`, `helium/ui/hide-pip-live-caption-button.patch`, `helium/ui/disable-ink-ripple-effect.patch`, `helium/ui/dont-antialias-rects.patch`, `helium/ui/fix-windows-ui-position.patch`, `helium/ui/native-frame-materials.patch`, `helium/ui/page-zoom-indicator.patch`, `helium/ui/add-more-zoom-presets.patch`, `helium/ui/helium-noise-page-info.patch`, `helium/ui/show-tabs-from-non-account-backends.patch`, `helium/ui/compact-debugger-warning.patch`, `helium/ui/progress-bar.patch`, `helium/ui/exclusive-access-bubble.patch`, `helium/ui/hide-page-actions-flag.patch`

### helium-windows 0.20.3.1

30 patches: 2 take, 0 adapt, 28 skip.

| Patch | Decision | Applies | Why |
|---|---|---|---|
| `ungoogled-chromium/windows/windows-disable-reorder-fix-linking.patch` | skip |  | Only needed after binary pruning |
| `ungoogled-chromium/windows/windows-disable-win-build-output.patch` | skip |  | Only needed after binary pruning |
| `ungoogled-chromium/windows/windows-disable-encryption.patch` | skip |  | Stores cookies and passwords unencrypted |
| `ungoogled-chromium/windows/windows-disable-machine-id.patch` | take | applies | No machine ID generation |
| `ungoogled-chromium/windows/windows-compile-mini-installer.patch` | skip |  | jaal ships with Velopack |
| `ungoogled-chromium/windows/windows-disable-event-log.patch` | skip |  | Workaround for a pruned build |
| `ungoogled-chromium/windows/windows-disable-rlz.patch` | take | applies | Windows half of disable-rlz |
| `ungoogled-chromium/windows/windows-fix-command-ids.patch` | skip |  | Command ID clashes from ungoogled UI patches jaal skips |
| `ungoogled-chromium/windows/windows-disable-download-warning-prompt.patch` | skip |  | Marks every download safe |
| `ungoogled-chromium/windows/windows-fix-building-without-safebrowsing.patch` | skip |  | Safe Browsing stays compiled in |
| `ungoogled-chromium/windows/windows-fix-remove-unused-preferences-fields.patch` | skip |  | Safe Browsing compile-out companion |
| `ungoogled-chromium/windows/windows-fix-missing-includes.patch` | skip |  | Take only if the build reports the missing include |

Skip, all 18: Helium's Windows branding, installer, build setup, PlayReady DRM and WinSparkle updater; jaal has its own branding, Velopack and Widevine

`helium/windows/change-branding.patch`, `helium/windows/helium-versioning.patch`, `helium/windows/setup-chromium-version-migration.patch`, `helium/windows/bundle-elevation-service.patch`, `helium/windows/rbe-linux-workers.patch`, `helium/windows/honor-swiftshader-buildflag.patch`, `helium/windows/drm/mf-fix-resize-cache.patch`, `helium/windows/drm/mf-fix-geometry.patch`, `helium/windows/drm/playready-sl2k-support.patch`, `helium/windows/drm/playready-persistent-license-support.patch`, `helium/windows/updater/winsparkle-drop-3rdparty-deps.patch`, `helium/windows/updater/winsparkle-api-extensions.patch`, `helium/windows/updater/winsparkle-headless-ui.patch`, `helium/windows/updater/glue.patch`, `helium/windows/updater/build-wiring.patch`, `helium/windows/updater/register.patch`, `helium/windows/updater/helper.patch`, `helium/windows/updater/update-notifications.patch`

### helium-macos 0.20.3.1

23 patches: 1 take, 0 adapt, 22 skip.

| Patch | Decision | Applies | Why |
|---|---|---|---|
| `ungoogled-chromium/macos/fix-disabling-safebrowsing.patch` | skip |  | Safe Browsing stays compiled in |
| `ungoogled-chromium/macos/fix-dsymutil.patch` | skip |  | Helium's symbol build; jaal builds with symbol_level 0 |
| `ungoogled-chromium/macos/no-unknown-warnings.patch` | skip |  | Helium's compiler setup |
| `helium/macos/fix-rust-allocator-in-component-builds.patch` | skip |  | Component builds only; jaal sets is_component_build = false |
| `helium/macos/move-macos-settings.patch` | skip |  | Chrome's Mac menus; the Mac port designs jaal's |
| `helium/macos/change-keychain-name.patch` | skip |  | Would encrypt cookies and passwords under a different Keychain item |
| `helium/macos/change-product-dir-name.patch` | skip |  | Helium's product folder |
| `helium/macos/rust-dep.patch` | skip |  | Adds a Rust allocator dep for Helium's Mac config; take only if the Mac build reports it |
| `helium/macos/rbe-linux-clang-wrapper.patch` | skip |  | Helium's remote build |
| `helium/macos/clean-main-menu.patch` | skip |  | Chrome's Mac menu; the Mac port designs jaal's |
| `rebel/macos/sparkle-integration.patch` | skip |  | Sparkle updater; jaal has its own |
| `helium/macos/updater/fixup-sparkle-glue.patch` | skip |  | Sparkle updater |
| `helium/macos/updater/sparkle2-integration.patch` | skip |  | Sparkle updater |
| `helium/macos/updater/disable-default-updater.patch` | skip |  | Sparkle setup |
| `helium/macos/applescript-tab-select-command.patch` | skip |  | No jaal use |
| `helium/macos/open-shortcuts-settings-action.patch` | skip |  | Helium's shortcuts page |
| `helium/macos/native-translation-context-option.patch` | skip |  | Context menu entry; out of scope |
| `helium/macos/prevent-reset-on-keychain-unavailability.patch` | take | applies (Mac) | A locked or unavailable Keychain no longer makes Chrome replace the key that encrypts saved passwords and cookies (Mac port) |
| `helium/macos/chromium-signing.patch` | skip |  | Helium's signing; jaal signs its own bundles |
| `helium/macos/lockdown-mode-imageio.patch` | skip |  | No jaal use yet |
| `helium/macos/disable-chromium-immersive-fullscreen.patch` | skip |  | Chrome's Mac fullscreen UI |
| `helium/macos/helium-immersive-fullscreen.patch` | skip |  | Chrome's Mac fullscreen UI |
| `helium/macos/fix-history-swiper-lifetime.patch` | skip |  | Chrome's BrowserView swipe; the Mac port uses jaal's window |

## Vendoring

```
engine/patches/helium/
  LICENSE                     Helium's GPL-3.0 text, copied from the tag
  LICENSE.ungoogled_chromium  ungoogled-chromium's BSD-3-Clause text
  NOTICE                      where these came from: repos, tags, commits, and that jaal changed them
  helium.lock                 the three repos with tag and commit, and Helium's Chromium version
  decisions.tsv               every patch in the three series: repo, patch, take|adapt|skip, reason, files left out
  patches/<repo>/<patch>      the refreshed copy of each taken or adapted patch
engine/patches/jaal/helium-fixups.patch   line-level adaptations, jaal's own
engine/patches/jaal/ublock-component.patch
```

`decisions.tsv` is the table above in machine form, one row per upstream patch, 399 rows. Vendored copies are never edited by hand. Line-level changes go in `jaal/helium-fixups.patch`, and leaving out a whole file goes in the drop column of `decisions.tsv`.

`engine/patches/series` gets the Helium patches first, in upstream order (helium, then helium-windows, then helium-macos), between `# helium:begin` and `# helium:end` lines that the script writes. Then `jaal/helium-fixups.patch`, then jaal's patches with `jaal/ublock-component.patch` after `jaal/firefox-primary-password-check.patch`, then the upstream backports. jaal's hooks go last so they're written against the Helium tree, as Ardia's are.

### `engine/scripts/helium.ts`

- `bun engine/scripts/helium.ts refresh --helium <dir> --windows <dir> --macos <dir>` rebuilds `patches/` and the series block:
  1. Each checkout must be at its `helium.lock` commit with no local changes.
  2. Every patch in the three series has exactly one row in `decisions.tsv`, and every row names a patch in a series. A new upstream patch fails here until a person adds its row.
  3. A take or adapt patch that touches a path inside a nested repo (any parent folder with its own `.git` under the Chromium checkout) fails, since `apply.ts` and `check.ts` can't restore it.
  4. Starting from clean copies of the touched files at the lock's Chromium commit (none for a file the patch creates), it applies each take or adapt patch in order, without its drop files, using GNU `patch -p1 -N -F3`. It refuses a patch that still fails.
  5. It writes each patch again as the exact diff between the state before and after it (`git diff --no-index`, rewritten to `a/` and `b/` paths), so every vendored copy applies with `git apply` and no fuzz.
  6. It prints which patches needed fuzz, so the PR can name them.
- `bun engine/scripts/helium.ts --check` needs no Chromium checkout and runs in `bun run check`. It fails when a take or adapt row has no file under `patches/`, a file there has no row, the series block differs from `decisions.tsv`'s order, or `NOTICE` doesn't name `helium.lock`'s commits.

### apply.ts, check.ts and the Depot workflows

The vendored patches are ordinary series entries, so [apply.ts](../engine/scripts/apply.ts) applies them and [check.ts](../engine/scripts/check.ts) compares the tree against them.

32 files don't exist at the locked commit until one of 10 taken patches writes them. Among them are `components/ungoogled/*` from `add-components-ungoogled`, the flag tables `chrome/browser/*_flag_{choices,entries}.h` from the three flag patches, the `helium_noise` folders from `noise/core` and `noise/canvas`, `net/url_request/trk_protocol_handler.*`, `services/network/public/cpp/referrer_sanitizer.*` and `third_party/ungoogled-chromium/LICENSE`. Both scripts already handle created files: they read each touched path at the lock commit with `filesAtCommit` in [lib.ts](../engine/scripts/lib.ts), which leaves out paths the commit lacks. `apply.ts` applies the series to those copies in a temporary folder, writes only files whose bytes changed, and deletes a created file once its patch leaves the series. `check.ts` writes no clean copy for a created file. [apply.test.ts](../engine/scripts/apply.test.ts) covers a series that creates a file.

Both workflows ([engine-windows.yml](../.github/workflows/engine-windows.yml), [engine-macos.yml](../.github/workflows/engine-macos.yml)) already run `apply.ts`, `check.ts`, `build.ts` and `package.ts`, so they pick up the patches and the uBO step in `build.ts` with no new workflow step. uBO's download needs the network, which the runners have.

The first build after the merge rebuilds most of Chromium: the patches edit headers that much of the tree includes (`chrome/common/pref_names.h`, `third_party/blink/public/common/features.h`, `net/base/features.h`, `content/public/common/content_features.cc`). Later builds are incremental again. Compare its time with the last full build in the Depot run history before reporting a number.

### Refreshing at a Chromium bump

1. Pick the Helium tag whose `chromium_version.txt` has the new lock's major version and the closest build number. Use the matching helium-windows and helium-macos tags (`<helium tag>.1`).
2. Check out the three tags under `C:\src\helium-ref\` as data and update `helium.lock`. Run none of their scripts.
3. Run `helium.ts refresh`. Add a `decisions.tsv` row for each new patch it names, using the rules in [What jaal keeps working](#what-jaal-keeps-working). Delete the row of each patch Helium removed.
4. Fix a taken patch that no longer applies by adding to `jaal/helium-fixups.patch` or by moving it to skip with the reason. Never edit a vendored copy.
5. Review `git diff engine/patches/helium` and name every changed taken patch in the PR.
6. Run `apply.ts`, `check.ts`, the build and the browser suite as in steps 2 to 7 below.

If Helium has no release for the new major yet, keep the old `helium.lock` and refresh against the new Chromium. Patches that fail move to `helium-fixups.patch` or to skip until Helium catches up.

## Built-in uBlock Origin

### How Helium does it

- uBO is a component extension compiled into the resource paks. `ublock-setup-sources` adds `third_party/ublock` with a `BUILD.gn` that packs every file into `ublock_resources.pak`. `ublock-install-as-component` adds `ComponentLoader::AddUBlock()`, loaded with Chrome's default component extensions, and allowlists the id `blockjmkbacgjkknlgpkjjiijinjdanf`. `add-component-l10n-support` and `add-component-managed-schema-support` make packed component extensions read `_locales` and managed storage.
- `ublock-reconfigure-defaults` takes Chrome's component privileges away from that id: no scripts on chrome:// pages or policy-blocked hosts, no automatic access to every extension API, no chrome://resources, and the user may disable it and choose whether it runs in incognito. It also pins uBO in the toolbar.
- The uBO build is [imputnet/uBlock](https://github.com/imputnet/uBlock) 1.75.0 (`deps.ini`), whose release zip has the same files as upstream's 1.75.0. Helium's changes are in its patches: a manifest key, and an `assets/assets.json` with every remote list URL removed.
- MV2 keeps working through ungoogled's `extensions-manifestv2.patch`. In Chromium 156 a component extension is exempt from the MV2 phase-out anyway: `manifest_v2_util::IsExtensionAffected` returns false for component locations (`extensions/browser/manifest_v2_util.cc`), and `webRequestBlocking` is still available to MV2 extensions (`extensions/common/api/_permission_features.json`).
- Filter lists update only through Helium's services (`ublock-helium-services` points uBO at `<services>/ubo/assets.json`) once the user consents in Helium's onboarding. Without that consent, the lists stay as built. uBO itself updates only with a Helium release.

### How Ardia does it

- Ardia turns Helium's copy off (`chromium-helium-ublock-off.patch`) and ships upstream uBO 1.77.4 (MV2), pinned by version and SHA-256 in `packages/ardiacore/scripts/ubo.sh`. That script adds a manifest key (id `fajbdaomknpkicfjcpipdmcpoamdmilh`) and edits several of uBO's defaults in `js/background.js` by exact string replacement.
- The files ship inside the app (`Contents/Resources/Extensions/ublock` on the Mac, `Extensions\ublock` on Windows from `scripts/windows/assemble-gpui.ps1`). `ardiacore_profile.mm` `loadComponentExtension` loads them with `ComponentLoader::AddOrReplace`, which skips the component allowlist.
- `chromium-component-extension-restricted-urls.patch` keeps it off the Web Store, chrome:// pages and other extensions' pages. `chromium-component-extension-disk-messages.patch` exists only because Helium's l10n patch broke `_locales` for a component loaded from disk.
- Ardia first shipped uBO Lite (MV3) and moved to full uBO. Chrome writes uBOL's declarativeNetRequest indexes next to the extension, which a signed, read-only bundle can't allow. MV2 uBO writes nothing there (Ardia's `spec/engine/build.md`, "Nothing writes into the app bundle").
- uBO updates its own filter lists from the hosts in its asset manifest, over the profile's network (Ardia's `spec/privacy.md`).

### jaal's approach

jaal ships upstream uBO's MV2 release beside the engine and loads it as a component extension from disk, as Ardia does. Helium's packed component would tie each uBO update to a Depot engine build and to Helium's fork and its services. Ardia's way updates uBO with any jaal release. It needs none of Helium's six packing and services patches, only one privilege patch, and Ardia runs it on Chromium 158 on Windows, Mac and Linux. Full uBO rather than uBO Lite because it blocks more (dynamic filtering, cosmetic and scriptlet filters, its own list updates) and writes nothing next to its files. The price is MV2: if Chromium deletes MV2's `webRequestBlocking`, jaal moves to uBO Lite with a writable copy, as Ardia's first version did. `check-adblock` fails at the bump that does it.

#### Files and pinning

- `engine/ublock.lock` holds `version`, `url` (the `uBlock0_<version>.chromium.zip` asset of [gorhill/uBlock](https://github.com/gorhill/uBlock/releases)), `sha256` of that zip, and `key`, jaal's own public key. Generate the key pair once with `openssl genrsa 2048` and keep only the base64 DER public key; component extensions aren't signed. The extension id follows from the key and never changes. Start at 1.77.4 (2026-11-27, SHA-256 `fe5c6ed9c6edfaf0dce1cff875b2629f647be40b8ac571c1a5f8fece8d22e5c4`, the same zip Ardia pins).
- `bun engine/scripts/ublock.ts --out <build dir>` downloads the zip into `target/ublock/`, checks the SHA-256, unpacks `uBlock0.chromium/` into `<build dir>/extensions/ublock`, sets `key` in `manifest.json`, and changes `prefetchingDisabled: true,` to `false,` in `js/background.js` (decision 4). It fails when that text isn't there exactly once. It writes `extensions/ublock/.jaal-ublock` with the version and the zip's hash, and does nothing when that already matches the lock. Unpacked, 1.77.4 is 28 MB, 19 MB of it bundled filter lists, so blocking works offline on first run.
- `build.ts` runs it after the build. `mirror-engine.ts` mirrors the folder with the rest of the engine. `package.ts` adds `extensions` to `WINDOWS_APP_FOLDERS`, puts the folder in the Mac bundle's `Contents/Resources/extensions/ublock`, and fails when `.jaal-ublock` doesn't match `ublock.lock`.
- `bun engine/scripts/ublock.ts --latest` prints the newest upstream release and its SHA-256 from the GitHub API. A uBO bump is a PR that changes `ublock.lock` only.

#### Loading and the switch

- New `engine/src/jaal/adblock.{h,cc}`: when a profile's extension system is ready, and the profile pref `jaal.adblock.enabled` is true (the default), call `extensions::ComponentLoader::Get(profile)->AddOrReplace(<exe dir>/extensions/ublock)`. When it's false, call `ComponentLoader::Remove(id)`. Changing the pref loads or unloads it at once in every open profile. Each space's profile gets its own instance and its own filter state. uBO's manifest says `"incognito": "split"`, so a private window gets its own instance.
- C API, appended to [jaal_engine.h](../engine/public/jaal_engine.h) as a minor ABI change: `adblock_get(profile, *enabled)` and `adblock_set(profile, enabled)`. Regenerate the bindings with `bindgen.ts` and add both to the Rust wrapper and the mock.
- Settings › Privacy (being built) shows "Block ads and trackers", on by default, through `adblock_set`. A "Filter lists" row opens uBO's `dashboard.html#3p-filters.html` in a tab. jaal's extensions list shows uBO as built in, not as a removable extension.

#### Privileges

`jaal/ublock-component.patch` rewrites Helium's `ublock-reconfigure-defaults` and Ardia's restricted-URLs patch as one jaal hook. `hooks.h` declares `extern const char* g_jaal_bundled_extension_id;`, defined in `extensions/common/manifest.cc`, with a `Manifest::IsJaalBundledExtension(id)` and a hashed-id variant next to it. `JaalMainDelegate` sets it in every process, since renderers check permissions too. Null keeps stock Chrome. For that id:

- `PermissionsData::CanExecuteScriptEverywhere` is false, and the policy-blocked-host and user-blocked-host checks apply.
- `PermissionsData::IsRestrictedUrl` keeps it off the Web Store, chrome:// pages and other extensions' pages.
- `SimpleFeature` doesn't grant every API to it as a component; it gets the APIs its manifest asks for.
- No chrome://resources or chrome://theme access (`ChromeContentBrowserClient`, `ChromeExtensionsClient`).

Each check gets a comment saying why, as [hooks.h](../engine/src/jaal/hooks.h) asks.

#### Keeping the lists current

uBO refreshes the lists that are on from the hosts in its `assets/assets.json` (ublockorigin.github.io, ublockorigin.pages.dev, cdn.jsdelivr.net, raw.githubusercontent.com, easylist-downloads.adblockplus.org, malware-filter.gitlab.io and others), on each list's own schedule, using the profile's network and proxy. The defaults in 1.77.4 are uBO's ads, badware, privacy, unbreak and quick-fix lists, EasyList, EasyPrivacy, URLhaus and Peter Lowe's list. On first run uBO also turns on the regional lists for the browser's language (`autoSelectRegionalFilterLists` in its `js/storage.js`). jaal doesn't change the list selection or the hosts. Each uBO bump also refreshes the bundled copies that a new profile starts from.

#### "Blocked N" in the site panel

Almost free. uBO sets its toolbar badge to the number of requests it blocked on the tab, and jaal already reads every extension's badge per tab (`GetDisplayBadgeText` in [extensions.cc](../engine/src/jaal/extensions.cc), the `badge` field of `extensions_list` in [jaal_engine.h](../engine/public/jaal_engine.h)). The site panel finds uBO's entry by id and shows "Blocked 12". uBO formats large counts itself ("12", ">1k", "12k"). Show its text as it is, and nothing when it's empty or blocking is off. This needs no engine change.

## Risks

- **Web Store and extensions.** jaal skips every patch that changes store URLs, update checks or download routing (`disable-webstore-urls`, `proxy-extension-downloads`, `spoof-extension-downloader-platform`, the extstore fix-ups). uBO as a component could script the store page without `ublock-component.patch`, and the patch stops that. `check-extension-install` guards both. `extensions-manifestv2` changes only how MV2 extensions are reported.
- **Google services lost.** Browser-level Google sign-in (`disable-gaia`), GCM and with it Web Push, variations, network time, domain reliability, Lens and Gemini menu entries, autofill crowdsourcing and the Privacy Sandbox ad APIs. Web Push and sync already need Google API keys, which jaal doesn't have. Signing in to Google websites, the Web Store, Google search and suggestions, Chrome's password manager and Translate keep working.
- **Patch rot.** 67 patches, 3,068 added and 2,956 removed lines across at most 314 files (disable-ai alone removes 695 lines across 60), against jaal's 17. The flag patches all append to the same tables (`about_flags.cc`, `ungoogled_flag_entries.h`, `helium_flag_entries.h`), so most bumps will need the refresh's fuzz for them, and `helium.ts refresh` rewrites them. Skipping the Safe Browsing compile-out, sync and all UI patches keeps out the largest and most often changed parts of Helium's series. New upstream patches can't slip in: the refresh fails until each one has a decision.
- **Build time.** One near-full rebuild on Depot after the merge, then incremental. uBO adds a 6 MB download per clean build and 28 MB to the app.
- **Import.** jaal's importer is unchanged. `modify-default-prefs` is taken without its password and autofill files, and `disable-unsupported-importers`, which drops password import, is skipped. The history decision (3) makes imported old history survive.
- **AI plan.** ungoogled's `disable-ai` is taken: the A6 spike ([docs/ai.md](ai.md) section 6) found the vault fills with jaal's own filler and needs none of Chrome's actor or Glic code. It also drops the password manager's ML form predictions, so sign-in forms are found by the regex parser alone, as in Helium. It edits `chrome/browser/browser_process.h`, which much of `//chrome` includes, so it lands with step 2's near-full rebuild. Nothing else taken touches jaal-ai's process, MCP or the Library.
- **Composer.** Search suggestions, preloading and the @history, @tabs and @bookmarks starter pack stay. `remove-navigation-source-param` drops a tracking parameter from search URLs, and `disable-google-host-detection` stops Chrome treating Google as special (no X-Client-Data header). Google stays a normal search engine with suggestions. `check-suggestions` and `check-address-bar` guard it.
- **Sites breaking.** uBO, third-party cookie blocking and fingerprint noise can each break a site. The site panel's uBO entry and Settings › Privacy are where users turn them off. A per-site "Allow ads on this site" is a follow-up.

## Build steps

Status, Dec 8: steps 1, 2 and 6 are done, built on Depot rather than locally (the laptop's `out/Release` was too stale for steps 3 to 5). Step 6 differs from the plan in three places. uBO's id is a constant in `engine/src/jaal/bundled_extension.h`, which Chrome's files include with `// nogncheck`, instead of a hook every process sets. Chrome's component allowlist accepts that id, and `adblock.cc` reads and localizes the manifest on the extension file thread before `ComponentLoader::Add`, instead of a blocking `AddOrReplace` on the UI thread. Incognito keeps Chrome's component default: uBO runs in private windows. Still to do: `check-adblock` (step 7), step 8 with uBO loaded, credits (step 9), and the Settings › Privacy row, which also adds the Rust wrapper for `adblock_get` and `adblock_set`.

For Sol workers. Do the steps in order on one branch from `main`, one commit per step, and stop at the first step that fails its check. Run every command from the repo root. Run builds and the browser suite with `run_in_background` and wait for them to finish. Each check is the behavior a user or the next step depends on, so don't change a check or a test to make it pass. Report each step's command and the last lines of its output in the PR description.

Inputs: Chromium at `C:\src\chromium\src` at the lock's commit, with `depot_tools` on PATH. Helium's three repos at the tags in [Sources](#sources), as data, under `C:\src\helium-ref\`. Never run their scripts.

1. **Vendor the patches.** Write `engine/patches/helium/` as in [Vendoring](#vendoring): copy `LICENSE` and `LICENSE.ungoogled_chromium` from the helium tag, write `NOTICE` and `helium.lock`, and write `decisions.tsv` from [Every patch](#every-patch), one row per patch, 399 rows, same decisions, reasons and dropped files. Write `engine/scripts/helium.ts` with `refresh` and `--check`, plus a `helium.test.ts` that checks `--check` fails on a missing patch file, an extra file and a reordered series. Add `--check` to `scripts/check.ts`. Run `refresh`.
   Done when `bun engine/scripts/helium.ts --check` prints ok, `refresh` reports the same 14 patches needing fuzz as the table's "refresh" rows, `engine/patches/helium/patches/` holds 66 files (the 67 take and adapt patches minus `ublock-reconfigure-defaults`), and `bun run check` passes.
2. **Fix-ups and the package list.** `apply.ts` and `check.ts` already handle files a patch creates ([apply.ts, check.ts and the Depot workflows](#applyts-checkts-and-the-depot-workflows)). Write `jaal/helium-fixups.patch` removing the `channel_selection.h` include from `chrome/browser/helium_flag_choices.h`, add it to the series after `# helium:end`, and remove `PrivacySandboxAttestationsPreloaded` from `WINDOWS_APP_FOLDERS` in `lib.ts`. Run `bun engine/scripts/apply.ts`, then `bun engine/scripts/check.ts`.
   Done when `apply.ts` prints `applied` for every series entry and `check.ts` prints `ok: 83 patches, …` (65 Helium, the fix-ups and jaal's 17; 84 once PR #76 is in).
3. **Build the engine.** `bun engine/scripts/build.ts`, then `bun engine/scripts/build.ts --release`. A compile error goes in `helium-fixups.patch` with a comment naming the Helium patch it fixes, never in a vendored copy. If a fix-up would be more than about 30 lines, move that Helium patch to skip with the reason instead and ask before continuing.
   Done when both builds exit 0.
4. **Package.** Run `package.ts` on `out/Daily` with `--ui target\release\jaal_ui.dll` into a folder under `target/`.
   Done when it exits 0 with no missing file.
5. **Browser suite.** Before step 1, run the suite on `main`'s engine build and save its result. Now `cargo build -p jaal-ui --release`, `bun engine/scripts/mirror-engine.ts`, and with `JAAL_ENGINE_OUT` set, `bun engine/scripts/checks.ts`.
   Done when every check that passed on `main` passes, each `engine/scripts/check-*.ts` is PASS (not FLAKY), and the PR lists the two results side by side.
6. **uBlock Origin.** Add `engine/ublock.lock`, `engine/scripts/ublock.ts` (with a test for a wrong SHA-256 and a missing `prefetchingDisabled` text), the `build.ts`, `mirror-engine.ts` and `package.ts` changes, `jaal/ublock-component.patch`, the hook and `JaalMainDelegate` change, `adblock.{h,cc}`, the C API, bindings, the Rust wrapper and the mock, all as in [jaal's approach](#jaals-approach). Rebuild.
   Done when `bun run check` passes, `check.ts` is ok, the engine builds, and in a fresh profile under `target/profiles/` uBO's id appears in `extensions_list` as a component extension.
7. **check-adblock.** Write `engine/scripts/check-adblock.ts` and `engine/test/adblock.html`, launched with `inBackground()` like every check. The check serves the fixture from a local server and starts the engine with `--host-resolver-rules="MAP ad.doubleclick.net 127.0.0.1:<port>, MAP allowed.jaal.test 127.0.0.1:<port>"`. The page loads `http://ad.doubleclick.net:<port>/ad.js` (EasyList and Peter Lowe's list block `||doubleclick.net^`) and `http://allowed.jaal.test:<port>/ok.js`. The server records every request. uBO is ready a few seconds after first launch, so reload the page until `ad.js` is blocked, for at most 60 seconds.
   - Run 1, fresh profile: passes when the server saw `ok.js` and never saw `ad.js` after the ready reload, and uBO's badge for the tab in `extensions_list` is at least `1`.
   - Run 2, fresh profile with `{"jaal":{"adblock":{"enabled":false}}}` written to `Default/Preferences` before launch: passes when the server saw both files.
   - It fails if uBO isn't loaded within 30 seconds or either run's condition fails. Add it to `checks.ts`.
   Done when it passes three runs in a row.
8. **Extension install.** Run `bun engine/scripts/check-extension-install.ts` with uBO loaded.
   Done when it passes. It installs Dark Reader from the Web Store, so uBO's restrictions and the skipped store patches are what it proves.
9. **Docs and license.** Update [engine.md](engine.md) (the series order and a link here), [AGENTS.md](../AGENTS.md)'s map, and the Depot runbook if `package.ts`'s output changed. Add uBO and Helium to chrome://credits if `add-credits` hasn't (check the page).
   Done when `bun run check` passes and chrome://credits lists ungoogled-chromium, Helium and uBlock Origin.
10. **PR.** Open the PR with steps 1 to 9's results and wait for CI. Don't start a Depot build: that needs the developer's go.

The site panel's "Blocked N" and the Settings › Privacy rows are UI work. Do them after step 7, in their own PR, and show them working with the [verify-jaal skill](../.agents/skills/verify-jaal/SKILL.md) and screenshots from the real browser.
