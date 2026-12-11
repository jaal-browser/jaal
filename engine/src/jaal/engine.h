#ifndef JAAL_ENGINE_H_INTERNAL_
#define JAAL_ENGINE_H_INTERNAL_

#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <vector>

#include "base/callback_list.h"
#include "base/files/file_path.h"
#include "base/functional/callback_forward.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/ref_counted_memory.h"
#include "base/memory/weak_ptr.h"
#include "base/scoped_multi_source_observation.h"
#include "base/scoped_observation.h"
#include "base/task/cancelable_task_tracker.h"
#include "base/timer/timer.h"
#include "chrome/browser/ui/browser_window/public/browser_collection.h"
#include "chrome/browser/profiles/profile_observer.h"
#include "chrome/browser/ui/browser_window/public/browser_collection_observer.h"
#include "chrome/browser/ui/tabs/tab_strip_model_observer.h"
#include "components/find_in_page/find_result_observer.h"
#include "components/sessions/core/tab_restore_service_observer.h"
#include "components/zoom/zoom_observer.h"
#include "jaal/public/jaal_engine.h"
#include "third_party/skia/include/core/SkBitmap.h"

class GURL;
class PrefChangeRegistrar;
class Profile;

namespace ui {
class Accelerator;
}
class ScopedKeepAlive;

namespace tabs {
class TabInterface;
}

namespace jaal {

jaal_status ApiOpenAgentWindow(jaal_browser_reply reply, void* user_data);
jaal_status ApiBrowserLeaseStart(jaal_handle tab, uint64_t* out_epoch);
jaal_status ApiBrowserLeaseStartGuarded(jaal_handle tab, uint64_t* out_epoch);
jaal_status ApiBrowserApprovalResolve(jaal_handle tab, uint64_t epoch,
                                      const char* request_id, uint8_t approve);
jaal_status ApiBrowserUploadSupply(jaal_handle tab, uint64_t epoch,
                                   const char* request_id,
                                   const char* paths_json,
                                   jaal_browser_reply reply, void* user_data);
jaal_status ApiBrowserOpenLeased(jaal_handle window, const char* url,
                                 jaal_handle* out_tab, uint64_t* out_epoch);
jaal_status ApiBrowserLeaseEnd(jaal_handle tab, uint64_t epoch);
jaal_status ApiBrowserLeaseSetOverlay(jaal_handle tab, uint64_t epoch,
                                      const jaal_agent_overlay* style);
jaal_status ApiBrowserLeaseChanges(jaal_handle tab, uint64_t epoch,
                                   jaal_browser_reply reply, void* user_data);
jaal_status ApiBrowserLeaseResume(jaal_handle tab, uint64_t epoch,
                                  uint64_t* out_epoch);
jaal_status ApiBrowserLeasePause(jaal_handle tab, uint64_t epoch);
jaal_status ApiBrowserSnapshot(jaal_handle tab, uint64_t epoch,
                               jaal_browser_reply reply, void* user_data);
jaal_status ApiBrowserScreenshot(jaal_handle tab, uint64_t epoch,
                                 jaal_browser_reply reply, void* user_data);
jaal_status ApiHistoryDeleteUrl(jaal_handle window, const char* url);
jaal_status ApiAdblockGet(jaal_handle window, uint8_t* out_enabled);
jaal_status ApiAdblockSet(jaal_handle window, uint8_t enabled);
jaal_status ApiBrowserAct(jaal_handle tab, uint64_t epoch, const char* request,
                          jaal_browser_reply reply, void* user_data);

class Importer;
class BrowserService;
class VaultTab;
class JaalBrowserWindow;
class ProfileDownloads;
class ProfileExtensions;
class WindowSuggestions;

int32_t AutoplayFlagsForNavigation(Profile* profile, const GURL& top_url);

// Maps objects to jaal_handle values: a slot plus a generation, so a handle
// used after its object is gone answers JAAL_ERR_GONE instead of reaching
// whatever reused the slot.
template <typename T>
class HandleRegistry {
 public:
  jaal_handle Add(T* object) {
    auto it = slot_of_.find(object);
    if (it != slot_of_.end()) {
      return {it->second, entries_[it->second].generation};
    }
    uint32_t slot;
    if (!free_slots_.empty()) {
      slot = free_slots_.back();
      free_slots_.pop_back();
    } else {
      // Slot 0 stays unused so the zero handle names nothing.
      if (entries_.empty()) {
        entries_.emplace_back();
      }
      slot = static_cast<uint32_t>(entries_.size());
      entries_.emplace_back();
    }
    entries_[slot].object = object;
    entries_[slot].generation += 1;
    slot_of_[object] = slot;
    return {slot, entries_[slot].generation};
  }

  // Returns the handle the object had, or the zero handle.
  jaal_handle Remove(T* object) {
    auto it = slot_of_.find(object);
    if (it == slot_of_.end()) {
      return {0, 0};
    }
    const uint32_t slot = it->second;
    const jaal_handle handle = {slot, entries_[slot].generation};
    entries_[slot].object = nullptr;
    free_slots_.push_back(slot);
    slot_of_.erase(it);
    return handle;
  }

  T* Get(jaal_handle handle) const {
    if (handle.slot == 0 || handle.slot >= entries_.size()) {
      return nullptr;
    }
    const Entry& entry = entries_[handle.slot];
    return entry.generation == handle.generation ? entry.object.get() : nullptr;
  }

  std::optional<jaal_handle> Find(T* object) const {
    auto it = slot_of_.find(object);
    if (it == slot_of_.end()) {
      return std::nullopt;
    }
    return jaal_handle{it->second, entries_[it->second].generation};
  }

  size_t size() const { return slot_of_.size(); }

  // Every live object, in no particular order.
  std::vector<T*> All() const {
    std::vector<T*> all;
    for (const auto& [object, slot] : slot_of_) {
      all.push_back(object);
    }
    return all;
  }

 private:
  struct Entry {
    raw_ptr<T> object = nullptr;
    uint32_t generation = 0;
  };
  std::vector<Entry> entries_;
  std::vector<uint32_t> free_slots_;
  std::map<T*, uint32_t> slot_of_;
};

// The engine side of jaal_engine.h: owns the handles, the event sink, the
// keep-alive and the quit state. Lives on the UI thread for the whole browser
// process.
class Engine : public TabStripModelObserver,
               public BrowserCollectionObserver,
               public ProfileObserver,
               public sessions::TabRestoreServiceObserver,
               public find_in_page::FindResultObserver,
               public zoom::ZoomObserver {
 public:
  static Engine& Get();

  Engine(const Engine&) = delete;
  Engine& operator=(const Engine&) = delete;

  // Called from the browser process's startup parts.
  void OnBrowserStarting();
  void StartUi(jaal_ui_main_fn ui_main);
  void OnMainLoopEnded();

  // Called by JaalBrowserWindow.
  void OnWindowCreated(JaalBrowserWindow* window);
  void OpenShellUrl(const std::string& url);
  // Closing `window` would cancel `download_count` running downloads; the
  // window waits for the app's window_confirm_close.
  void OnCloseWithDownloads(JaalBrowserWindow* window, int download_count);
  void OnWindowDestroyed(JaalBrowserWindow* window);
  void OnWindowStateChanged(JaalBrowserWindow* window);
  // A raw key down that reached a page of `window`. Before the page gets it
  // (`before_page`), returns true when the app's shortcut filter claims the
  // key, and the page must not see it. After the page left it unhandled,
  // tells the app and returns false.
  bool OnPageKeyDown(JaalBrowserWindow* window,
                     int key_code,
                     int blink_modifiers,
                     bool before_page);
  void OnComposerInput(JaalBrowserWindow* window, std::string text,
                       uint32_t key_code, uint32_t modifiers);

  // True while the app is inside one of the calls below. Anything that would
  // send a window message to the app's own views waits for the next task
  // then, because the app's UI toolkit can't be re-entered.
  bool in_api_call() const { return api_call_depth_ > 0; }
  void EnterApiCall() { ++api_call_depth_; }
  void LeaveApiCall() { --api_call_depth_; }

  // The C API, one method per call.
  jaal_status SetEventSink(jaal_event_sink sink, void* user_data);
  jaal_status GetPref(jaal_handle window, const char* name, char* json,
                      uint32_t json_size, uint32_t* out_size);
  jaal_status SetPref(jaal_handle window, const char* name, const char* json);
  jaal_status GetSiteAutoplay(jaal_handle window, const char* url,
                              uint8_t* out_allowed);
  jaal_status SetSiteAutoplay(jaal_handle window, const char* url,
                              uint8_t allowed);
  jaal_status HistoryDeleteUrl(jaal_handle window, const char* url);
  // The built-in uBlock Origin's switch, in adblock.cc.
  jaal_status AdblockGet(jaal_handle window, uint8_t* out_enabled);
  jaal_status AdblockSet(jaal_handle window, uint8_t enabled);
  jaal_status Quit();
  jaal_status WindowCreate(jaal_handle* out_window);
  jaal_status WindowClose(jaal_handle window);
  jaal_status WindowNativeHandle(jaal_handle window, void** out_handle);
  jaal_status WindowSetPageRect(jaal_handle window, jaal_rect rect);
  jaal_status TabOpenRestored(jaal_handle window,
                              const char* url,
                              const char* title,
                              jaal_handle* out_tab);
  jaal_status TabOpen(jaal_handle window,
                      const char* url,
                      uint8_t foreground,
                      jaal_handle* out_tab,
                      bool typed = false);
  jaal_status SetDefaultSearch(jaal_handle window, const char* engine_id);
  jaal_status SearchUrl(jaal_handle window,
                        const char* query,
                        char* json,
                        uint32_t json_size,
                        uint32_t* out_size);
  jaal_status TabClose(jaal_handle tab);
  jaal_status TabActivate(jaal_handle tab);
  jaal_status TabLoad(jaal_handle tab, const char* url);
  jaal_status SetShortcutFilter(jaal_shortcut_filter filter, void* user_data);
  jaal_status WindowSetPagePlacement(jaal_handle window,
                                     jaal_placement placement);
  jaal_status WindowAttachView(jaal_handle window,
                               void* native_view,
                               const jaal_view_options* options);
  jaal_status WindowAttachOverlay(jaal_handle window, void* native_view);
  jaal_status WindowAttachOverlayPopup(jaal_handle window,
                                       void* native_view,
                                       const jaal_view_options* options,
                                       bool passive);
  jaal_status WindowSetOverlayBlurs(jaal_handle window,
                                    uint32_t pixel_width,
                                    uint32_t pixel_height,
                                    float scale,
                                    const jaal_overlay_blur* blurs,
                                    uint32_t count);
  jaal_status WindowUpdateView(jaal_handle window,
                               void* native_view,
                               const jaal_view_options* options);
  jaal_status WindowDetachView(jaal_handle window, void* native_view);
  jaal_status WindowFocusPage(jaal_handle window);
  jaal_status WindowSetState(jaal_handle window, jaal_window_state state);
  jaal_status WindowCreateWith(const jaal_window_options* options,
                               jaal_handle* out_window);
  void OpenAgentWindow(
      base::OnceCallback<void(jaal_status, jaal_handle)> reply);
  jaal_status SubProfileOpen(jaal_handle window, jaal_handle* out_window);
  jaal_status SubProfileClose(jaal_handle window);
  jaal_status TabMedia(jaal_handle tab, jaal_media_action action);
  jaal_status TabCommand(jaal_handle tab, jaal_tab_command command);
  jaal_status WindowConfirmClose(jaal_handle window, uint8_t close);
  jaal_status SuggestStart(jaal_handle window,
                           const char* text,
                           uint32_t cursor,
                           uint8_t prevent_inline);
  jaal_status RefreshComposer(jaal_handle window);
  jaal_status SuggestStop(jaal_handle window);
  jaal_status SuggestionsList(jaal_handle window,
                              char* json,
                              uint32_t json_size,
                              uint32_t* out_size);
  jaal_status ImportScan();
  jaal_status ImportSources(char* json, uint32_t json_size, uint32_t* out_size);
  jaal_status ImportStart(jaal_handle window, const char* request);
  jaal_status ImportPasswordsCsv(jaal_handle window, const char* path);
  jaal_status ImportStatus(char* json, uint32_t json_size, uint32_t* out_size);

  jaal_status BrowserLeaseStart(jaal_handle tab, uint64_t* out_epoch,
                               bool guarded = false,
                               const GURL* initial_url = nullptr);
  jaal_status BrowserLeaseEnd(jaal_handle tab, uint64_t epoch);
  jaal_status BrowserLeaseSetOverlay(jaal_handle tab, uint64_t epoch,
                                    const jaal_agent_overlay* style);
  jaal_status BrowserLeaseChanges(jaal_handle tab, uint64_t epoch,
                                  jaal_browser_reply reply, void* user_data);
  jaal_status BrowserLeaseResume(jaal_handle tab, uint64_t epoch,
                                 uint64_t* out_epoch);
  jaal_status BrowserLeasePause(jaal_handle tab, uint64_t epoch);
  jaal_status BrowserSnapshot(jaal_handle tab, uint64_t epoch,
                              jaal_browser_reply reply, void* user_data);
  jaal_status RewindReadPage(jaal_handle tab, const char* url, uint32_t width,
                            jaal_rewind_reply reply, void* user_data);
  jaal_status BrowserAct(jaal_handle tab, uint64_t epoch, const char* request,
                        jaal_browser_reply reply, void* user_data);
  jaal_status BrowserScreenshot(jaal_handle tab, uint64_t epoch,
                                jaal_browser_reply reply, void* user_data);
  jaal_status BrowserApprovalResolve(jaal_handle tab, uint64_t epoch,
                                      const char* request_id, bool approve);
  jaal_status BrowserUploadSupply(jaal_handle tab, uint64_t epoch,
                                  const char* request_id,
                                  const char* paths_json,
                                  jaal_browser_reply reply, void* user_data);
  jaal_status BrowserOpenLeased(jaal_handle window, const char* url,
                                jaal_handle* out_tab, uint64_t* out_epoch);
  jaal_status VaultListAccounts(jaal_handle tab, uint64_t epoch, char* json,
                                uint32_t json_size, uint32_t* out_size);
  jaal_status VaultListLogins(jaal_handle window, char* json,
                              uint32_t json_size, uint32_t* out_size);
  jaal_status VaultFill(jaal_handle tab, uint64_t epoch, const char* account_id,
                        bool submit, jaal_browser_reply reply, void* user_data);
  jaal_status VaultClear(jaal_handle tab, uint64_t epoch);
  jaal_status VaultFillValue(jaal_handle tab, uint64_t epoch, const char* ref,
                             const char* value, jaal_browser_reply reply,
                             void* user_data);
  jaal_status VaultSealState(jaal_handle tab, uint8_t* out_sealed);
  jaal_status VaultAuthenticate(jaal_handle window, const char* reason,
                                jaal_browser_reply reply, void* user_data);
  jaal_status VaultLock(jaal_handle window);
  jaal_status WindowSetPaint(jaal_handle window,
                             const jaal_window_paint* paint);
  jaal_status WindowSetStyle(jaal_handle window,
                             const jaal_window_style* style);
  jaal_status WindowBeginDrag(jaal_handle window);
  jaal_status TabNavigate(jaal_handle tab, jaal_nav_action action);
  jaal_status ImageCopy(uint32_t id,
                        int32_t* out_width,
                        int32_t* out_height,
                        uint8_t* pixels,
                        uint32_t pixels_size);
  jaal_status TabFaviconCopy(jaal_handle tab,
                             uint32_t id,
                             uint8_t* png,
                             uint32_t png_size,
                             uint32_t* out_size);
  jaal_status RequestPageFavicon(jaal_handle window, const char* url);
  jaal_status ExtensionsList(jaal_handle tab,
                             char* json,
                             uint32_t json_size,
                             uint32_t* out_size);
  jaal_status ExtensionSetPinned(jaal_handle window,
                                 const char* extension_id,
                                 uint8_t pinned);
  jaal_status ExtensionRunAction(jaal_handle tab,
                                 const char* extension_id,
                                 jaal_rect anchor);
  jaal_status TabRestoreClosed(jaal_handle window);
  jaal_status WindowRestoreSession(jaal_handle window);
  jaal_status TabMove(jaal_handle tab, int32_t index);
  jaal_status TabFind(jaal_handle tab,
                      const char* text,
                      bool forward,
                      bool match_case);
  jaal_status TabFindStop(jaal_handle tab);
  jaal_status WindowSetPromptAnchor(jaal_handle window, jaal_rect anchor);
  jaal_status DownloadsList(jaal_handle window,
                            char* json,
                            uint32_t json_size,
                            uint32_t* out_size);
  jaal_status DownloadAct(jaal_handle window,
                          uint32_t id,
                          jaal_download_action action);
  // A key the page left alone in `window`: when it is an extension's
  // shortcut for its action, runs the action as a click on its button
  // would, with the popup hanging from the address field. Returns whether
  // the key was one.
  bool RunExtensionActionShortcut(JaalBrowserWindow* window,
                                  const ui::Accelerator& accelerator);
  jaal_status WindowProfileDir(jaal_handle window,
                               char* path,
                               uint32_t path_size,
                               uint32_t* out_size);

  // The options of the window being created right now. Chrome's window
  // factory has no room for them, so the new JaalBrowserWindow reads them
  // here.
  const jaal_window_options& creating_window_options() const {
    return creating_window_options_;
  }

  static const jaal_engine_api* GetApi(uint32_t abi_major,
                                       uint32_t struct_size);

 private:
  friend class base::NoDestructor<Engine>;

  void OnAgentProfileLoaded(
      const base::FilePath& path,
      base::OnceCallback<void(jaal_status, jaal_handle)> reply,
      Profile* profile);

  // What an event carries until it is delivered. Strings are owned here and
  // lent to the app only for the callback.
  struct PendingEvent {
    jaal_event_kind kind;
    jaal_handle window = {0, 0};
    jaal_handle tab = {0, 0};
    std::string url;
    std::string title;
    bool loading = false;
    bool active = false;
    uint32_t key_code = 0;
    uint32_t modifiers = 0;
    bool key_reserved = false;
    bool can_go_back = false;
    bool can_go_forward = false;
    uint32_t favicon = 0;
    int index = -1;
    bool window_closing = false;
    bool closed_before_commit = false;
    int find_matches = 0;
    int find_active = 0;
    bool find_final = false;
    bool audible = false;
    bool muted = false;
    int zoom_percent = 100;
    jaal_crash_status crash_status = JAAL_CRASH_NONE;
    int download_count = 0;
    bool window_active = false;
    jaal_window_state window_state = JAAL_WINDOW_NORMAL;
    int client_width = 0;
    int client_height = 0;
    float scale = 1.0f;
    uint64_t lease_epoch = 0;
    jaal_browser_action_kind action_kind{};
    jaal_browser_action_phase action_phase{};
    jaal_rect action_rect{};
    uint32_t edit_count = 0;
    bool action_ok = false;
    scoped_refptr<base::RefCountedMemory> favicon_png;
  };

  Engine();
  ~Engine() override;

  // TabStripModelObserver:
  void OnTabStripModelChanged(TabStripModel* tab_strip_model,
                              const TabStripModelChange& change,
                              const TabStripSelectionChange& selection) override;
  void OnTabChangedAt(tabs::TabInterface* tab,
                      TabChangeType change_type) override;

  // BrowserCollectionObserver:
  void OnBrowserClosed(BrowserWindowInterface* browser) override;

  // ProfileObserver:
  void OnProfileWillBeDestroyed(Profile* profile) override;

  // sessions::TabRestoreServiceObserver:
  void TabRestoreServiceLoaded(sessions::TabRestoreService* service) override;
  void TabRestoreServiceDestroyed(
      sessions::TabRestoreService* service) override;

  // Reopens the newest entry of `service` into `window`. False when there is
  // none.
  bool RestoreMostRecentClosed(JaalBrowserWindow* window,
                               sessions::TabRestoreService* service);
  // Session restore finished for `profile`, which had `tab_count` tabs.
  void OnSessionRestored(Profile* profile, int tab_count);

  // find_in_page::FindResultObserver:
  void OnFindResultAvailable(content::WebContents* web_contents) override;
  void OnFindTabHelperDestroyed(find_in_page::FindTabHelper* helper) override;

  // zoom::ZoomObserver: a tab's zoom changed, by tab_command or by Ctrl and
  // the wheel on the page.
  void OnZoomChanged(
      const zoom::ZoomController::ZoomChangedEventData& data) override;
  void OnZoomControllerDestroyed(
      zoom::ZoomController* zoom_controller) override;

  // The extensions of `profile`, watched from the first time the app asks.
  ProfileExtensions& ExtensionsFor(Profile* profile);
  ProfileDownloads& DownloadsFor(Profile* profile);
  void OnDownloadsChanged();
  void OnDownloadStarted(Profile* profile);
  // Posts one JAAL_EVENT_EXTENSIONS_CHANGED for any number of changes
  // before it is delivered: an ad blocker can change its badge on every
  // request a page makes.
  void OnExtensionsChanged();

  // Never delivers synchronously: the app must not see a callback while it is
  // inside a call.
  void PostEvent(PendingEvent event);
  void WatchPrefs(Profile* profile);
  void OnPrefChanged(Profile* profile, const char* name);
  void DeliverEvent(PendingEvent event);
  PendingEvent TabStateEvent(tabs::TabInterface* tab, jaal_handle window);
  std::optional<jaal_handle> WindowHandleForTab(tabs::TabInterface* tab);
  // The image ID of the tab's favicon at its window's scale, or 0 when the
  // page has none. Stores a new image when the icon changed since the last
  // event, and drops the one it replaces.
  uint32_t FaviconImageFor(tabs::TabInterface* tab);
  void ForgetFavicon(tabs::TabInterface* tab);

  void OnClosingAllBrowsers(bool closing);
  void MaybeFinishQuit();

  jaal_event_sink sink_ = nullptr;
  raw_ptr<void> sink_user_data_ = nullptr;
  jaal_shortcut_filter shortcut_filter_ = nullptr;
  raw_ptr<void> shortcut_filter_user_data_ = nullptr;
  int api_call_depth_ = 0;
  jaal_window_options creating_window_options_ = {};

  HandleRegistry<JaalBrowserWindow> windows_;
  std::vector<std::string> pending_shell_urls_;
  HandleRegistry<tabs::TabInterface> tabs_;
  BrowserService* BrowserServiceForTab(jaal_handle tab);
  uint64_t browser_lease_epoch_ = 0;

  // The tab's vault once its lease checks out, or null with `status` set.
  VaultTab* VaultForLease(jaal_handle tab, uint64_t epoch, jaal_status& status);
  // Locks `profile`'s vault and tells each of its windows.
  void LockVault(Profile* profile);
  // Locking Windows locks every vault. Polled: Chrome has no lock event on
  // every platform, and ui::CheckIdleStateIsLocked is cheap.
  void WatchScreenLock();
  base::RepeatingTimer screen_lock_timer_;
  bool screen_locked_ = false;

  // Each tab's favicon as the app last heard of it. `generation` is the
  // bitmap's Skia generation ID, so an icon that didn't change keeps its
  // image ID and the app doesn't copy it again.
  struct Favicon {
    uint32_t generation = 0;
    uint32_t image = 0;
    std::vector<uint8_t> png;
  };
  std::map<tabs::TabInterface*, Favicon> favicons_;
  base::CancelableTaskTracker favicon_requests_;
  // Each extension's action icon, the same way: the ID changes with the icon.
  std::map<std::string, Favicon> extension_icons_;
  // Only current images: image_copy answers JAAL_ERR_GONE for the rest.
  std::map<uint32_t, SkBitmap> images_;
  uint32_t next_image_id_ = 1;
  // The image ID for `bitmap`: `known`'s, while it is the same bitmap, or a
  // new one that replaces it.
  uint32_t StoreImage(Favicon& known, const SkBitmap& bitmap);

  std::map<Profile*, std::unique_ptr<ProfileExtensions>> extensions_;
  std::map<Profile*, std::unique_ptr<ProfileDownloads>> downloads_;
  // Each window's address-bar suggestions, made at its first suggest_start.
  std::map<JaalBrowserWindow*, std::unique_ptr<WindowSuggestions>>
      suggestions_;
  // Windows with a JAAL_EVENT_SUGGESTIONS posted and not yet delivered:
  // providers can report many times while one query runs.
  std::set<JaalBrowserWindow*> suggestions_event_pending_;
  void OnSuggestionsChanged(JaalBrowserWindow* window);
  WindowSuggestions& SuggestionsFor(JaalBrowserWindow* window);
  void OnComposerCatalog(JaalBrowserWindow* window, std::string json);
  void OnComposerHistoryCleared(JaalBrowserWindow* window);
  // Other browsers' data, from the first import_scan on.
  std::unique_ptr<Importer> importer_;
  Importer& ImporterInstance();
  // The profile an import goes into: `window`'s, or the one new windows
  // open in for the zero handle. Null for a stale handle.
  Profile* ImportProfile(jaal_handle window);
  void OnImportProgress();
  bool import_event_pending_ = false;
  bool downloads_event_pending_ = false;
  base::ScopedMultiSourceObservation<Profile, ProfileObserver>
      profile_observations_{this};
  std::map<Profile*, std::unique_ptr<PrefChangeRegistrar>> pref_registrars_;
  bool extensions_event_pending_ = false;

  // Windows whose Ctrl+Shift+T came before Chrome had read the closed tabs
  // from disk, by the service they wait for.
  std::map<sessions::TabRestoreService*, jaal_handle> waiting_for_closed_tabs_;
  base::ScopedMultiSourceObservation<sessions::TabRestoreService,
                                     sessions::TabRestoreServiceObserver>
      tab_restore_observations_{this};
  // The window each profile's session restore goes into, until it finishes.
  std::map<Profile*, jaal_handle> restoring_sessions_;
  base::CallbackListSubscription session_restored_subscription_;

  // The tabs tab_find has searched, for their results.
  base::ScopedMultiSourceObservation<find_in_page::FindTabHelper,
                                     find_in_page::FindResultObserver>
      find_observations_{this};
  // Every tab's zoom, watched from when it joins a window.
  base::ScopedMultiSourceObservation<zoom::ZoomController, zoom::ZoomObserver>
      zoom_observations_{this};

  // Holds the browser process alive with no windows, the job Chrome's
  // AppController does on the Mac. Dropped only once a quit is committed.
  std::unique_ptr<ScopedKeepAlive> keep_alive_;
  bool quitting_ = false;
  bool will_quit_sent_ = false;
  base::CallbackListSubscription closing_all_browsers_subscription_;
  base::ScopedObservation<BrowserCollection, BrowserCollectionObserver>
      browser_collection_observation_{this};

  base::WeakPtrFactory<Engine> weak_factory_{this};
};

// Marks the time the app spends inside one engine call. Every Api* entry
// point holds one.
class ScopedApiCall {
 public:
  ScopedApiCall() { Engine::Get().EnterApiCall(); }
  ScopedApiCall(const ScopedApiCall&) = delete;
  ScopedApiCall& operator=(const ScopedApiCall&) = delete;
  ~ScopedApiCall() { Engine::Get().LeaveApiCall(); }
};

}  // namespace jaal

#endif  // JAAL_ENGINE_H_INTERNAL_
