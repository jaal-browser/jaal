#include "jaal/engine.h"

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <string_view>
#include <utility>

#include "base/check.h"
#include "base/command_line.h"
#include "base/compiler_specific.h"
#include "base/containers/span.h"
#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/logging.h"
#include "base/no_destructor.h"
#include "base/process/kill.h"
#include "base/strings/stringprintf.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "base/values.h"
#include "build/build_config.h"
#include "chrome/app/chrome_command_ids.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/extensions/commands/command_service.h"
#include "chrome/browser/extensions/extension_action_runner.h"
#include "chrome/browser/extensions/extension_view_host.h"
#include "chrome/browser/extensions/extension_view_host_factory.h"
#include "chrome/browser/favicon/favicon_service_factory.h"
#include "chrome/browser/lifetime/application_lifetime_desktop.h"
#include "chrome/browser/prefs/session_startup_pref.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/search_engines/template_url_prepopulate_data_resolver_factory.h"
#include "chrome/browser/search_engines/template_url_service_factory.h"
#include "chrome/browser/sessions/session_restore.h"
#include "chrome/browser/sessions/session_service_factory.h"
#include "chrome/browser/sessions/tab_restore_service_factory.h"
#include "chrome/browser/tab_list/tab_removed_reason.h"
#include "chrome/browser/ui/browser_commands.h"
#include "chrome/browser/ui/browser_live_tab_context.h"
#include "chrome/browser/ui/browser_tabrestore.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface_iterator.h"
#include "chrome/browser/ui/browser_window/public/create_browser_window.h"
#include "chrome/browser/ui/browser_window/public/desktop_browser_window_capabilities.h"
#include "chrome/browser/ui/browser_window/public/global_browser_collection.h"
#include "chrome/browser/ui/navigator/browser_navigator.h"
#include "chrome/browser/ui/navigator/browser_navigator_params.h"
#include "chrome/browser/ui/startup/startup_tab.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "chrome/common/pref_names.h"
#include "components/content_settings/core/browser/host_content_settings_map.h"
#include "components/content_settings/core/common/content_settings.h"
#include "components/content_settings/core/common/pref_names.h"
#include "components/favicon/content/content_favicon_driver.h"
#include "components/favicon/core/favicon_service.h"
#include "components/favicon_base/favicon_types.h"
#include "components/find_in_page/find_notification_details.h"
#include "components/find_in_page/find_tab_helper.h"
#include "components/find_in_page/find_types.h"
#include "components/keep_alive_registry/keep_alive_types.h"
#include "components/keep_alive_registry/scoped_keep_alive.h"
#include "components/password_manager/core/common/password_manager_pref_names.h"
#include "components/prefs/pref_change_registrar.h"
#include "components/prefs/pref_service.h"
#include "components/search_engines/default_search_manager.h"
#include "components/search_engines/template_url.h"
#include "components/search_engines/template_url_prepopulate_data_resolver.h"
#include "components/search_engines/template_url_service.h"
#include "components/sessions/content/session_tab_helper.h"
#include "components/sessions/core/live_tab_context.h"
#include "components/sessions/core/serialized_navigation_entry.h"
#include "components/sessions/core/serialized_user_agent_override.h"
#include "components/sessions/core/tab_restore_service.h"
#include "components/sessions/core/tab_restore_types.h"
#include "components/tabs/public/tab_interface.h"
#include "components/zoom/zoom_controller.h"
#include "content/public/browser/browser_thread.h"
#include "content/public/browser/media_session.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/reload_type.h"
#include "content/public/browser/web_contents.h"
#include "extensions/browser/extension_action.h"
#include "extensions/browser/extension_action_manager.h"
#include "extensions/browser/extension_registry.h"
#include "extensions/common/api/extension_action/action_info.h"
#include "extensions/common/command.h"
#include "extensions/common/extension.h"
#include "jaal/autoplay_flags.h"
#include "jaal/browser_service.h"
#include "jaal/browser_window.h"
#include "jaal/downloads.h"
#include "jaal/extensions.h"
#include "jaal/importer.h"
#include "jaal/suggestions.h"
#include "media/base/media_switches.h"
#include "third_party/blink/public/mojom/autoplay/autoplay.mojom.h"
#include "third_party/skia/include/core/SkImageInfo.h"
#include "ui/base/accelerators/accelerator.h"
#include "ui/base/page_transition_types.h"
#include "ui/base/window_open_disposition.h"
#include "ui/gfx/codec/png_codec.h"
#include "ui/gfx/image/image.h"
#include "ui/gfx/image/image_skia.h"
#include "ui/gfx/image/image_skia_rep.h"
#include "url/gurl.h"
#include "url/url_constants.h"

#if BUILDFLAG(IS_WIN)
#include "ui/views/win/hwnd_util.h"
#endif

namespace jaal {

namespace {

// Every call must come from the UI thread (docs/engine.md › The C API, rule 1).
#define JAAL_CHECK_UI_THREAD() \
  DCHECK_CURRENTLY_ON(content::BrowserThread::UI)

// Marks the time the app spends inside one engine call.
class ScopedApiCall {
 public:
  ScopedApiCall() { Engine::Get().EnterApiCall(); }
  ScopedApiCall(const ScopedApiCall&) = delete;
  ScopedApiCall& operator=(const ScopedApiCall&) = delete;
  ~ScopedApiCall() { Engine::Get().LeaveApiCall(); }
};

bool HasAutoplayException(HostContentSettingsMap& settings, const GURL& url) {
  content_settings::SettingInfo info;
  return settings.GetContentSetting(url, url, ContentSettingsType::AUTOPLAY,
                                    &info) == CONTENT_SETTING_ALLOW &&
         !info.primary_pattern.MatchesAllHosts();
}

struct SettingPref {
  const char* name;
  const char* path;
};

constexpr SettingPref kSettingsPrefs[] = {
    {"default_search", DefaultSearchManager::kDefaultSearchProviderDataPrefName},
    {"startup", prefs::kRestoreOnStartup},
    {"download_directory", prefs::kDownloadDefaultDirectory},
    {"block_autoplay", prefs::kBlockAutoplayEnabled},
    {"https_first", prefs::kHttpsOnlyModeEnabled},
    {"save_passwords", password_manager::prefs::kCredentialsEnableService},
    {"cookie_controls", prefs::kCookieControlsMode},
};

const SettingPref* FindSettingPref(const char* name) {
  if (!name) {
    return nullptr;
  }
  const auto it = std::ranges::find_if(kSettingsPrefs, [name](const auto& pref) {
    return std::string_view(name) == pref.name;
  });
  return it == std::end(kSettingsPrefs) ? nullptr : it;
}

}  // namespace

int32_t AutoplayFlagsForNavigation(Profile* profile, const GURL& top_url) {
  // Preserve Chromium's explicit developer override used by the media check.
  if (base::CommandLine::ForCurrentProcess()->GetSwitchValueASCII(
          switches::kAutoplayPolicy) ==
      switches::autoplay::kNoUserGestureRequiredPolicy) {
    return blink::mojom::kAutoplayFlagNone;
  }
  if (!profile->GetPrefs()->GetBoolean(prefs::kBlockAutoplayEnabled)) {
    return blink::mojom::kAutoplayFlagNone;
  }

  // Keep browser pages and extension UI under their normal policy.
  if (!(top_url.SchemeIsHTTPOrHTTPS() || top_url.SchemeIsFile() ||
        top_url.SchemeIs(url::kDataScheme) || top_url.SchemeIsBlob())) {
    return blink::mojom::kAutoplayFlagNone;
  }
  auto* settings = HostContentSettingsMapFactory::GetForProfile(profile);
  if (settings && HasAutoplayException(*settings, top_url)) {
    return blink::mojom::kAutoplayFlagForceAllow;
  }
  return kAutoplayFlagRequirePageInteraction;
}

// static
Engine& Engine::Get() {
  static base::NoDestructor<Engine> engine;
  return *engine;
}

Engine::Engine() = default;
Engine::~Engine() = default;

void Engine::OnBrowserStarting() {
  keep_alive_ = std::make_unique<ScopedKeepAlive>(
      // jaal's stand-in for Chrome's Mac AppController, which is what holds
      // this origin in Chrome.
      KeepAliveOrigin::APP_CONTROLLER, KeepAliveRestartOption::DISABLED);
  closing_all_browsers_subscription_ = chrome::AddClosingAllBrowsersCallback(
      base::BindRepeating(&Engine::OnClosingAllBrowsers,
                          weak_factory_.GetWeakPtr()));
  browser_collection_observation_.Observe(GlobalBrowserCollection::GetInstance());
  session_restored_subscription_ =
      SessionRestore::RegisterOnSessionRestoredCallback(base::BindRepeating(
          &Engine::OnSessionRestored, weak_factory_.GetWeakPtr()));
}

void Engine::StartUi(jaal_ui_main_fn ui_main) {
  JAAL_CHECK_UI_THREAD();
  // Posted first, so it reaches the app before anything its own calls cause.
  PostEvent({.kind = JAAL_EVENT_STARTED});
  ui_main(&Engine::GetApi);
}

void Engine::OnMainLoopEnded() {
  browser_collection_observation_.Reset();
  extensions_.clear();
  downloads_.clear();
  pref_registrars_.clear();
  importer_.reset();
  profile_observations_.RemoveAllObservations();
  waiting_for_closed_tabs_.clear();
  tab_restore_observations_.RemoveAllObservations();
  restoring_sessions_.clear();
  session_restored_subscription_ = {};
  closing_all_browsers_subscription_ = {};
  sink_ = nullptr;
  sink_user_data_ = nullptr;
  shortcut_filter_ = nullptr;
  shortcut_filter_user_data_ = nullptr;
}

void Engine::OnWindowCreated(JaalBrowserWindow* window) {
  windows_.Add(window);
  // Before any tab: a page may start a download as it loads.
  DownloadsFor(window->browser()->GetProfile());
  WatchPrefs(window->browser()->GetProfile());
  window->browser()->GetTabStripModel()->AddObserver(this);
}

void Engine::OpenShellUrl(const std::string& url) {
  JAAL_CHECK_UI_THREAD();
  if (quitting_) {
    return;
  }
  std::optional<jaal_handle> target;
  ForEachCurrentBrowserWindowInterfaceOrderedByActivation(
      [&](BrowserWindowInterface* browser) {
        auto* window = JaalBrowserWindow::FromBrowser(browser);
        if (window && !browser->GetProfile()->IsOffTheRecord() &&
            !browser->capabilities()->IsAttemptingToCloseBrowser()) {
          target = windows_.Find(window);
        }
        return !target.has_value();
      });
  if (!target) {
    // Setup owns the first window. Keep links until it hands over to the UI.
    pending_shell_urls_.push_back(url);
    return;
  }
  jaal_handle tab;
  if (TabOpen(*target, url.c_str(), true, &tab) == JAAL_OK) {
    windows_.Get(*target)->Activate();
  }
}

void Engine::OnWindowDestroyed(JaalBrowserWindow* window) {
  suggestions_.erase(window);
  suggestions_event_pending_.erase(window);
  window->browser()->GetTabStripModel()->RemoveObserver(this);
  const jaal_handle handle = windows_.Remove(window);
  PostEvent({.kind = JAAL_EVENT_WINDOW_CLOSED, .window = handle});
}

void Engine::OnWindowStateChanged(JaalBrowserWindow* window) {
  const std::optional<jaal_handle> handle = windows_.Find(window);
  if (!handle) {
    return;
  }
  PendingEvent event = {.kind = JAAL_EVENT_WINDOW_STATE, .window = *handle};
  event.window_active = window->IsActive();
  event.window_state = window->GetState();
  event.client_width = window->GetClientSize().width();
  event.client_height = window->GetClientSize().height();
  event.scale = window->GetScale();
  PostEvent(std::move(event));
}

bool Engine::OnPageKeyDown(JaalBrowserWindow* window,
                           int key_code,
                           int blink_modifiers,
                           bool before_page) {
  // Blink's shift, control, alt and meta bits are JAAL_MOD_*'s.
  const uint32_t modifiers = static_cast<uint32_t>(blink_modifiers) & 0xFu;
  if (before_page &&
      (!shortcut_filter_ ||
       !shortcut_filter_(shortcut_filter_user_data_.get(),
                         static_cast<uint32_t>(key_code), modifiers))) {
    return false;
  }
  PendingEvent event = {.kind = JAAL_EVENT_KEY};
  event.window = windows_.Find(window).value_or(jaal_handle{0, 0});
  event.key_code = static_cast<uint32_t>(key_code);
  event.modifiers = modifiers;
  event.key_reserved = before_page;
  PostEvent(std::move(event));
  return before_page;
}

void Engine::OnComposerInput(JaalBrowserWindow* window, std::string text,
                             uint32_t key_code, uint32_t modifiers) {
  if (auto handle = windows_.Find(window)) {
    PendingEvent event = {.kind = JAAL_EVENT_COMPOSER_INPUT};
    event.window = *handle;
    event.url = std::move(text);
    event.key_code = key_code;
    event.modifiers = modifiers & 0xFu;
    PostEvent(std::move(event));
  }
}

void Engine::OnTabStripModelChanged(TabStripModel* tab_strip_model,
                                    const TabStripModelChange& change,
                                    const TabStripSelectionChange& selection) {
  if (change.type() == TabStripModelChange::kInserted) {
    for (const auto& inserted : change.GetInsert()->contents) {
      const jaal_handle tab = tabs_.Add(inserted.tab);
      // A tab moving between windows arrives here again; one observation
      // per controller.
      if (zoom::ZoomController* zoom =
              zoom::ZoomController::FromWebContents(inserted.tab->GetContents());
          zoom && !zoom_observations_.IsObservingSource(zoom)) {
        zoom_observations_.AddObservation(zoom);
      }
      PendingEvent event = TabStateEvent(inserted.tab, {0, 0});
      event.kind = JAAL_EVENT_TAB_INSERTED;
      event.tab = tab;
      event.index = inserted.index;
      PostEvent(std::move(event));
    }
  } else if (change.type() == TabStripModelChange::kMoved) {
    const TabStripModelChange::Move* move = change.GetMove();
    if (const std::optional<jaal_handle> tab = tabs_.Find(move->tab)) {
      PostEvent({.kind = JAAL_EVENT_TAB_MOVED,
                 .tab = *tab,
                 .index = move->to_index});
    }
  } else if (change.type() == TabStripModelChange::kRemoved) {
    for (const auto& removed : change.GetRemove()->contents) {
      // A tab moving to another window keeps its handle; it arrives there as
      // an insert.
      if (removed.remove_reason ==
          TabRemovedReason::kInsertedIntoOtherTabStrip) {
        continue;
      }
      const jaal_handle tab = tabs_.Remove(removed.tab);
      ForgetFavicon(removed.tab);
      PostEvent({.kind = JAAL_EVENT_TAB_REMOVED,
                 .tab = tab,
                 .window_closing = tab_strip_model->closing_all(),
                 .closed_before_commit =
                     removed.contents &&
                     removed.contents->GetController().IsInitialBlankNavigation()});
    }
  }

  if (selection.active_tab_changed() && selection.new_tab) {
    PostEvent(TabStateEvent(selection.new_tab, {0, 0}));
    if (const auto window = WindowHandleForTab(selection.new_tab)) {
      PostEvent({.kind = JAAL_EVENT_NATIVE_MODAL,
                 .window = *window,
                 .active = selection.new_tab->IsBlocked()});
    }
  }
}

void Engine::OnTabChangedAt(tabs::TabInterface* tab,
                            TabChangeType change_type) {
  if (change_type == TabChangeType::kAll ||
      change_type == TabChangeType::kLoadingOnly) {
    PostEvent(TabStateEvent(tab, {0, 0}));
  } else if (change_type == TabChangeType::kBlockedOnly && tab->IsActivated()) {
    if (const auto window = WindowHandleForTab(tab)) {
      PostEvent({.kind = JAAL_EVENT_NATIVE_MODAL,
                 .window = *window,
                 .active = tab->IsBlocked()});
    }
  }
}

void Engine::OnBrowserClosed(BrowserWindowInterface* browser) {
  MaybeFinishQuit();
}

Engine::PendingEvent Engine::TabStateEvent(tabs::TabInterface* tab,
                                           jaal_handle window) {
  PendingEvent event = {.kind = JAAL_EVENT_TAB_STATE};
  event.tab = tabs_.Find(tab).value_or(jaal_handle{0, 0});
  event.window = WindowHandleForTab(tab).value_or(window);
  content::WebContents* contents = tab->GetContents();
  event.url = contents->GetVisibleURL().spec();
  event.title = base::UTF16ToUTF8(contents->GetTitle());
  event.loading = contents->IsLoading();
  event.active = tab->IsActivated();
  event.can_go_back = contents->GetController().CanGoBack();
  event.can_go_forward = contents->GetController().CanGoForward();
  event.favicon = FaviconImageFor(tab);
  // Chrome's browser tells the tab strip when either changes, which sends
  // this event again.
  event.audible = contents->IsCurrentlyAudible();
  event.muted = contents->IsAudioMuted();
  if (zoom::ZoomController* zoom =
          zoom::ZoomController::FromWebContents(contents)) {
    event.zoom_percent = zoom->GetZoomPercent();
  }
  // A dead renderer marks the contents crashed and tells the tab strip,
  // which sends this event; a reload clears it the same way. Chrome draws a
  // sad tab here; with Webium's guards on, jaal's window has none, and the
  // app draws its own.
  if (contents->IsCrashed()) {
    switch (contents->GetCrashedStatus()) {
      case base::TERMINATION_STATUS_PROCESS_WAS_KILLED:
#if BUILDFLAG(IS_CHROMEOS)
      case base::TERMINATION_STATUS_PROCESS_WAS_KILLED_BY_OOM:
#endif
        event.crash_status = JAAL_CRASH_KILLED;
        break;
      case base::TERMINATION_STATUS_OOM:
        event.crash_status = JAAL_CRASH_OUT_OF_MEMORY;
        break;
      default:
        event.crash_status = JAAL_CRASH_CRASHED;
        break;
    }
  }
  return event;
}

void Engine::OnZoomChanged(
    const zoom::ZoomController::ZoomChangedEventData& data) {
  tabs::TabInterface* tab =
      tabs::TabInterface::MaybeGetFromContents(data.web_contents);
  if (tab && tabs_.Find(tab)) {
    PostEvent(TabStateEvent(tab, {0, 0}));
  }
}

void Engine::OnZoomControllerDestroyed(zoom::ZoomController* zoom_controller) {
  zoom_observations_.RemoveObservation(zoom_controller);
}

uint32_t Engine::FaviconImageFor(tabs::TabInterface* tab) {
  // Chrome's tab helpers attach the driver to every tab; a page without an
  // icon, such as a local file, leaves it invalid.
  content::WebContents* contents = tab->GetContents();
  auto* driver = favicon::ContentFaviconDriver::FromWebContents(contents);
  // The driver reads the last committed page, while the sidebar can already
  // show a pending navigation's URL.
  if (contents->GetVisibleURL() != contents->GetLastCommittedURL() ||
      !driver || !driver->FaviconIsValid() || driver->GetFavicon().IsEmpty()) {
    ForgetFavicon(tab);
    return 0;
  }
  float scale = 1.0f;
  if (BrowserWindowInterface* browser = tab->GetBrowserWindowInterface()) {
    if (JaalBrowserWindow* window = JaalBrowserWindow::FromBrowser(browser)) {
      scale = window->GetScale();
    }
  }
  // The pixels for the window's scale, so the icon is sharp on a 150% or 200%
  // display. ImageSkia resizes from the nearest size it has.
  const SkBitmap& bitmap =
      driver->GetFavicon().AsImageSkia().GetRepresentation(scale).GetBitmap();
  if (bitmap.drawsNothing()) {
    ForgetFavicon(tab);
    return 0;
  }
  return StoreImage(favicons_[tab], bitmap);
}

uint32_t Engine::StoreImage(Favicon& known, const SkBitmap& bitmap) {
  if (known.image && known.generation == bitmap.getGenerationID()) {
    return known.image;
  }
  if (known.image) {
    images_.erase(known.image);
  }
  known.png.clear();
  known.generation = bitmap.getGenerationID();
  known.image = next_image_id_++;
  images_[known.image] = bitmap;
  return known.image;
}

void Engine::ForgetFavicon(tabs::TabInterface* tab) {
  auto it = favicons_.find(tab);
  if (it == favicons_.end()) {
    return;
  }
  images_.erase(it->second.image);
  favicons_.erase(it);
}

std::optional<jaal_handle> Engine::WindowHandleForTab(tabs::TabInterface* tab) {
  BrowserWindowInterface* browser = tab->GetBrowserWindowInterface();
  if (!browser) {
    return std::nullopt;
  }
  JaalBrowserWindow* window = JaalBrowserWindow::FromBrowser(browser);
  return window ? windows_.Find(window) : std::nullopt;
}

void Engine::PostEvent(PendingEvent event) {
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Engine::DeliverEvent,
                                weak_factory_.GetWeakPtr(), std::move(event)));
}

void Engine::DeliverEvent(PendingEvent event) {
  if (event.kind == JAAL_EVENT_DOWNLOADS_CHANGED) {
    downloads_event_pending_ = false;
  }
  if (event.kind == JAAL_EVENT_IMPORT_PROGRESS) {
    // Changes from here on need a new event; the app reads the status after
    // this one.
    import_event_pending_ = false;
  }
  if (event.kind == JAAL_EVENT_SUGGESTIONS) {
    // Changes from here on need a new event; the app reads the list after
    // this one.
    if (JaalBrowserWindow* window = windows_.Get(event.window)) {
      suggestions_event_pending_.erase(window);
    }
  }
  if (event.kind == JAAL_EVENT_EXTENSIONS_CHANGED) {
    // Changes from here on need a new event; the app reads the list after
    // this one.
    extensions_event_pending_ = false;
  }
  if (!sink_) {
    return;
  }
  jaal_event out = {};
  out.struct_size = sizeof(jaal_event);
  out.kind = event.kind;
  out.window = event.window;
  out.tab = event.tab;
  // An explicit empty URL on removal means the tab never showed a page.
  out.url = event.url.empty() && !event.closed_before_commit
                ? nullptr
                : event.url.c_str();
  out.title = event.title.empty() ? nullptr : event.title.c_str();
  out.loading = event.loading;
  out.active = event.active;
  out.key_code = event.key_code;
  out.modifiers = event.modifiers;
  out.key_reserved = event.key_reserved;
  out.index = event.index;
  out.window_closing = event.window_closing;
  out.find_matches = event.find_matches;
  out.find_active = event.find_active;
  out.find_final = event.find_final;
  out.window_active = event.window_active;
  out.window_state = event.window_state;
  out.client_width = event.client_width;
  out.client_height = event.client_height;
  out.scale = event.scale;
  out.can_go_back = event.can_go_back;
  out.can_go_forward = event.can_go_forward;
  out.favicon = event.favicon;
  out.audible = event.audible;
  out.muted = event.muted;
  out.zoom_percent = event.zoom_percent;
  out.crash_status = event.crash_status;
  out.download_count = event.download_count;
  out.lease_epoch = event.lease_epoch;
  if (event.favicon_png) {
    out.favicon_png = event.favicon_png->data();
    out.favicon_png_size = static_cast<uint32_t>(event.favicon_png->size());
  }
  sink_(sink_user_data_.get(), &out);
}

BrowserService* Engine::BrowserServiceForTab(jaal_handle handle) {
  auto* tab = tabs_.Get(handle);
  return tab ? BrowserService::FromWebContents(tab->GetContents()) : nullptr;
}

jaal_status Engine::BrowserLeaseStart(jaal_handle handle, uint64_t* out_epoch,
                                      bool guarded, const GURL* initial_url) {
  if (!out_epoch) {
    return JAAL_ERR_INVALID;
  }
  auto* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  if (tab->IsBlocked()) {
    return JAAL_ERR_DENIED;
  }
  auto* contents = tab->GetContents();
  BrowserService::ApprovalEvent approval;
  if (guarded) {
    approval = base::BindRepeating(
        [](base::WeakPtr<Engine> engine, jaal_handle tab, uint64_t epoch,
           std::string summary) {
          if (engine) {
            engine->PostEvent({.kind = JAAL_EVENT_BROWSER_APPROVAL,
                               .tab = tab,
                               .url = std::move(summary),
                               .lease_epoch = epoch});
          }
        },
        weak_factory_.GetWeakPtr(), handle);
  }
  BrowserService::CreateForWebContents(contents);
  const auto status = BrowserService::FromWebContents(contents)->Start(
      ++browser_lease_epoch_, base::BindRepeating(
          [](base::WeakPtr<Engine> engine, jaal_handle tab, jaal_event_kind kind,
             uint64_t epoch) {
            if (engine) {
              engine->PostEvent({.kind = kind, .tab = tab, .lease_epoch = epoch});
            }
          }, weak_factory_.GetWeakPtr(), handle), std::move(approval), initial_url);
  if (status == JAAL_OK) {
    *out_epoch = browser_lease_epoch_;
  }
  return status;
}

jaal_status Engine::BrowserLeaseEnd(jaal_handle tab, uint64_t epoch) {
  auto* service = BrowserServiceForTab(tab);
  return service ? service->End(epoch) : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserLeasePause(jaal_handle tab, uint64_t epoch) {
  auto* service = BrowserServiceForTab(tab);
  return service ? service->Pause(epoch) : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserOpenLeased(jaal_handle window, const char* url,
                                    jaal_handle* out_tab, uint64_t* out_epoch) {
  if (!url || !out_tab || !out_epoch) {
    return JAAL_ERR_INVALID;
  }
  const GURL target(url);
  if (!target.is_valid() || !target.SchemeIsHTTPOrHTTPS() ||
      target.has_username() || target.has_password()) {
    return JAAL_ERR_INVALID;
  }
  jaal_handle tab = {};
  const auto open = TabOpen(window, "about:blank", false, &tab);
  if (open != JAAL_OK) {
    return open;
  }
  const auto lease = BrowserLeaseStart(tab, out_epoch, /*guarded=*/true, &target);
  if (lease != JAAL_OK) {
    TabClose(tab);
    return lease;
  }
  *out_tab = tab;
  return JAAL_OK;
}

jaal_status Engine::BrowserApprovalResolve(jaal_handle tab, uint64_t epoch,
                                          const char* request_id, bool approve) {
  if (!request_id) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->ResolveApproval(epoch, request_id, approve)
                 : JAAL_ERR_GONE;
}

namespace {

BrowserService::Reply BrowserReply(jaal_browser_reply reply, void* user_data) {
  return base::BindOnce(
      [](jaal_browser_reply reply, uintptr_t user_data, jaal_status status,
         std::string json) {
        reply(reinterpret_cast<void*>(user_data), status,
              status == JAAL_OK ? json.c_str() : nullptr);
      }, reply, reinterpret_cast<uintptr_t>(user_data));
}

}  // namespace

jaal_status Engine::BrowserSnapshot(jaal_handle tab, uint64_t epoch,
                                    jaal_browser_reply reply, void* user_data) {
  if (!reply) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->Snapshot(epoch, BrowserReply(reply, user_data))
                 : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserAct(jaal_handle tab, uint64_t epoch,
                               const char* request, jaal_browser_reply reply,
                               void* user_data) {
  if (!request || !reply) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->Act(epoch, request, BrowserReply(reply, user_data))
                 : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserScreenshot(jaal_handle tab, uint64_t epoch,
                                      jaal_browser_reply reply,
                                      void* user_data) {
  if (!reply) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->Screenshot(epoch, BrowserReply(reply, user_data))
                 : JAAL_ERR_GONE;
}

// Quitting ---------------------------------------------------------------

jaal_status Engine::Quit() {
  JAAL_CHECK_UI_THREAD();
  if (quitting_) {
    return JAAL_OK;
  }
  quitting_ = true;
  if (GlobalBrowserCollection::GetInstance()->IsEmpty()) {
    MaybeFinishQuit();
    return JAAL_OK;
  }
  // Runs every window's beforeunload checks; any of them can cancel, which
  // reaches OnClosingAllBrowsers(false).
  chrome::CloseAllBrowsersAndQuit();
  return JAAL_OK;
}

void Engine::OnClosingAllBrowsers(bool closing) {
  if (!closing && quitting_) {
    quitting_ = false;
    PostEvent({.kind = JAAL_EVENT_QUIT_CANCELLED});
  }
}

void Engine::MaybeFinishQuit() {
  if (!quitting_ || will_quit_sent_ ||
      !GlobalBrowserCollection::GetInstance()->IsEmpty()) {
    return;
  }
  // Every window closed, so every beforeunload passed: the quit is committed.
  will_quit_sent_ = true;
  PostEvent({.kind = JAAL_EVENT_WILL_QUIT});
  // Dropped after the event so the app hears it before the loop ends. With
  // the last keep-alive gone, Chrome ends its main loop.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<Engine> engine) {
                       if (engine) {
                         engine->keep_alive_.reset();
                       }
                     },
                     weak_factory_.GetWeakPtr()));
}

// The C API ---------------------------------------------------------------

jaal_status Engine::SetEventSink(jaal_event_sink sink, void* user_data) {
  JAAL_CHECK_UI_THREAD();
  sink_ = sink;
  sink_user_data_ = user_data;
  return JAAL_OK;
}

jaal_status Engine::WindowCreate(jaal_handle* out_window) {
  const jaal_window_options options = {.struct_size =
                                           sizeof(jaal_window_options)};
  return WindowCreateWith(&options, out_window);
}

jaal_status Engine::WindowCreateWith(const jaal_window_options* options,
                                     jaal_handle* out_window) {
  JAAL_CHECK_UI_THREAD();
  if (!out_window || !options ||
      options->struct_size < sizeof(jaal_window_options)) {
    return JAAL_ERR_INVALID;
  }
  if (quitting_) {
    return JAAL_ERR_CANCELLED;
  }
  Profile* profile = ProfileManager::GetLastUsedProfileAllowedByPolicy();
  if (!profile) {
    return JAAL_ERR_INTERNAL;
  }
  if (GetBrowserWindowCreationStatusForProfile(*profile) !=
      BrowserWindowInterface::CreationStatus::kOk) {
    return JAAL_ERR_DENIED;
  }
  creating_window_options_ = *options;
  BrowserWindowInterface* browser = CreateBrowserWindow(
      BrowserWindowCreateParams(*profile, /*from_user_gesture=*/true));
  creating_window_options_ = {};
  JaalBrowserWindow* window = JaalBrowserWindow::FromBrowser(browser);
  if (!window) {
    // The window hook isn't installed, so Chrome made its own window.
    return JAAL_ERR_INTERNAL;
  }
  window->Show();
  *out_window = windows_.Find(window).value();
  // The app lays its views out from this.
  OnWindowStateChanged(window);
  for (const auto& url : std::exchange(pending_shell_urls_, {})) {
    jaal_handle tab;
    TabOpen(*out_window, url.c_str(), true, &tab);
  }
  return JAAL_OK;
}

jaal_status Engine::WindowClose(jaal_handle handle) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  window->Close();
  return JAAL_OK;
}

jaal_status Engine::WindowNativeHandle(jaal_handle handle, void** out_handle) {
  JAAL_CHECK_UI_THREAD();
  if (!out_handle) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
#if BUILDFLAG(IS_WIN)
  *out_handle = views::HWNDForNativeWindow(window->GetNativeWindow());
  return JAAL_OK;
#elif BUILDFLAG(IS_MAC)
  *out_handle = window->GetNativeNSWindowHandle();
  return *out_handle ? JAAL_OK : JAAL_ERR_GONE;
#else
  return JAAL_ERR_UNSUPPORTED;
#endif
}

jaal_status Engine::WindowSetPageRect(jaal_handle handle, jaal_rect rect) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  if (rect.width < 0 || rect.height < 0) {
    return JAAL_ERR_INVALID;
  }
  window->SetPageRect(gfx::Rect(rect.x, rect.y, rect.width, rect.height));
  return JAAL_OK;
}

jaal_status Engine::TabOpen(jaal_handle window_handle,
                            const char* url,
                            uint8_t foreground,
                            jaal_handle* out_tab,
                            bool typed) {
  JAAL_CHECK_UI_THREAD();
  if (!url || !out_tab) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(window_handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  const GURL gurl(url);
  if (!gurl.is_valid()) {
    return JAAL_ERR_INVALID;
  }
  const auto transition =
      typed ? ui::PageTransitionFromInt(ui::PAGE_TRANSITION_TYPED |
                                        ui::PAGE_TRANSITION_FROM_ADDRESS_BAR)
            : ui::PAGE_TRANSITION_AUTO_TOPLEVEL;
  NavigateParams params(window->browser(), gurl, transition);
  params.disposition = foreground ? WindowOpenDisposition::NEW_FOREGROUND_TAB
                                  : WindowOpenDisposition::NEW_BACKGROUND_TAB;
  Navigate(&params);
  if (!params.navigated_or_inserted_contents) {
    return JAAL_ERR_INTERNAL;
  }
  tabs::TabInterface* tab = tabs::TabInterface::MaybeGetFromContents(
      params.navigated_or_inserted_contents);
  if (!tab) {
    return JAAL_ERR_INTERNAL;
  }
  // Normally the insert already registered it; Add() returns that handle.
  *out_tab = tabs_.Add(tab);
  return JAAL_OK;
}

jaal_status Engine::TabOpenRestored(jaal_handle handle,
                                    const char* url,
                                    const char* title,
                                    jaal_handle* out_tab) {
  JAAL_CHECK_UI_THREAD();
  if (!url || !title || !out_tab) {
    return JAAL_ERR_INVALID;
  }
  const GURL page(url);
  if (!page.is_valid() || !page.SchemeIsHTTPOrHTTPS()) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  sessions::SerializedNavigationEntry entry;
  entry.set_index(0);
  entry.set_virtual_url(page);
  entry.set_title(base::UTF8ToUTF16(title));
  entry.set_transition_type(ui::PAGE_TRANSITION_AUTO_TOPLEVEL);
  BrowserWindowInterface* browser = window->browser();
  content::WebContents* contents = chrome::AddRestoredTab(
      browser, base::span_from_ref(entry), browser->tab_strip_model()->count(),
      /*selected_navigation=*/0, /*extension_app_id=*/{}, /*group=*/{},
      /*select=*/false, /*pin=*/false, base::TimeTicks(), base::Time(),
      /*storage_namespace=*/nullptr, /*user_agent_override=*/{},
      /*extra_data=*/{}, /*from_session_restore=*/false,
      /*is_active_browser=*/std::nullopt);
  if (!contents) {
    return JAAL_ERR_INTERNAL;
  }
  *out_tab = tabs_.Add(tabs::TabInterface::GetFromContents(contents));
  return JAAL_OK;
}

void Engine::WatchPrefs(Profile* profile) {
  if (pref_registrars_.contains(profile)) {
    return;
  }
  auto registrar = std::make_unique<PrefChangeRegistrar>();
  registrar->Init(profile->GetPrefs());
  for (const auto& setting : kSettingsPrefs) {
    if (profile->GetPrefs()->FindPreference(setting.path)) {
      registrar->Add(setting.path,
                     base::BindRepeating(&Engine::OnPrefChanged,
                                         weak_factory_.GetWeakPtr(), profile,
                                         setting.name));
    }
  }
  pref_registrars_[profile] = std::move(registrar);
}

void Engine::OnPrefChanged(Profile* profile, const char* name) {
  ForEachCurrentBrowserWindowInterfaceOrderedByActivation(
      [&](BrowserWindowInterface* browser) {
        if (browser->GetProfile() == profile) {
          if (auto handle = windows_.Find(JaalBrowserWindow::FromBrowser(browser))) {
            PostEvent({.kind = JAAL_EVENT_PREF_CHANGED,
                       .window = *handle, .title = name});
          }
        }
        return true;
      });
}

jaal_status Engine::GetPref(jaal_handle handle, const char* name, char* json,
                            uint32_t json_size, uint32_t* out_size) {
  JAAL_CHECK_UI_THREAD();
  const auto* setting = FindSettingPref(name);
  if (!setting || !out_size) {
    return JAAL_ERR_INVALID;
  }
  auto* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  auto* profile = window->browser()->GetProfile();
  const auto* pref = profile->GetPrefs()->FindPreference(setting->path);
  if (!pref) {
    return JAAL_ERR_UNSUPPORTED;
  }
  bool editable = pref->IsUserModifiable() && !profile->IsOffTheRecord();
  base::Value value = pref->GetValue()->Clone();
  if (std::string_view(name) == "default_search") {
    auto* service = TemplateURLServiceFactory::GetForProfile(profile);
    if (!service) {
      return JAAL_ERR_UNSUPPORTED;
    }
    const auto* selected = service->GetDefaultSearchProvider();
    editable &= service->CanDefaultSearchProviderBeModifiedByUser();
    value = base::Value(selected ? base::UTF16ToUTF8(selected->short_name())
                                 : std::string());
  } else if (std::string_view(name) == "startup" && pref->IsDefaultValue()) {
    // jaal restores the last session for profiles with no explicit choice.
    value = base::Value(SessionStartupPref::kPrefValueLast);
  }
  base::DictValue result;
  result.Set("value", std::move(value));
  result.Set("editable", editable);
  const auto text = base::WriteJson(result);
  if (!text) {
    return JAAL_ERR_INTERNAL;
  }
  *out_size = text->size();
  if (json) {
    if (json_size < text->size()) {
      return JAAL_ERR_INVALID;
    }
    std::copy(text->begin(), text->end(), json);
  }
  return JAAL_OK;
}

jaal_status Engine::SetPref(jaal_handle handle, const char* name, const char* json) {
  JAAL_CHECK_UI_THREAD();
  const auto* setting = FindSettingPref(name);
  if (!setting || !json || std::string_view(json).size() > 32768) {
    return JAAL_ERR_INVALID;
  }
  auto* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  auto* profile = window->browser()->GetProfile();
  auto* pref_service = profile->GetPrefs();
  const auto* pref = pref_service->FindPreference(setting->path);
  if (!pref) {
    return JAAL_ERR_UNSUPPORTED;
  }
  if (profile->IsOffTheRecord() || !pref->IsUserModifiable()) {
    return JAAL_ERR_DENIED;
  }
  auto value = base::JSONReader::Read(json, base::JSON_PARSE_RFC);
  if (!value) {
    return JAAL_ERR_INVALID;
  }
  const std::string_view key(name);
  if (key == "default_search") {
    return value->is_string() && value->GetString().find('\0') == std::string::npos
               ? SetDefaultSearch(handle, value->GetString().c_str())
               : JAAL_ERR_INVALID;
  }
  if (value->type() != pref->GetType() ||
      (key == "startup" &&
       value->GetInt() != SessionStartupPref::kPrefValueLast &&
       value->GetInt() != SessionStartupPref::kPrefValueNewTab) ||
      (key == "cookie_controls" &&
       (value->GetInt() < 0 || value->GetInt() > 2))) {
    return JAAL_ERR_INVALID;
  }
  if (key == "download_directory") {
    const auto& utf8 = value->GetString();
    if (utf8.find('\0') != std::string::npos) {
      return JAAL_ERR_INVALID;
    }
    const auto path = base::FilePath::FromUTF8Unsafe(utf8);
    if (!path.IsAbsolute() || path.ReferencesParent()) {
      return JAAL_ERR_INVALID;
    }
    pref_service->SetFilePath(setting->path, path);
  } else {
    pref_service->Set(setting->path, *value);
  }
  return JAAL_OK;
}

jaal_status Engine::GetSiteAutoplay(jaal_handle handle,
                                   const char* raw_url,
                                   uint8_t* out_allowed) {
  JAAL_CHECK_UI_THREAD();
  GURL url(raw_url ? raw_url : "");
  if (!out_allowed || !url.SchemeIsHTTPOrHTTPS() || !url.is_valid()) {
    return JAAL_ERR_INVALID;
  }
  auto* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  auto* settings = HostContentSettingsMapFactory::GetForProfile(
      window->browser()->GetProfile());
  *out_allowed = HasAutoplayException(*settings, url);
  return JAAL_OK;
}

jaal_status Engine::SetSiteAutoplay(jaal_handle handle,
                                   const char* raw_url,
                                   uint8_t allowed) {
  JAAL_CHECK_UI_THREAD();
  GURL url(raw_url ? raw_url : "");
  if (!url.SchemeIsHTTPOrHTTPS() || !url.is_valid()) {
    return JAAL_ERR_INVALID;
  }
  auto* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  auto* settings = HostContentSettingsMapFactory::GetForProfile(
      window->browser()->GetProfile());
  settings->SetContentSettingDefaultScope(
      url, url, ContentSettingsType::AUTOPLAY,
      allowed ? CONTENT_SETTING_ALLOW : CONTENT_SETTING_DEFAULT);
  return JAAL_OK;
}

jaal_status Engine::SetDefaultSearch(jaal_handle handle, const char* engine_id) {
  JAAL_CHECK_UI_THREAD();
  if (!engine_id) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  static constexpr std::pair<std::string_view, std::u16string_view> kKeywords[] = {
      {"google", u"google.com"},
      {"bing", u"bing.com"},
      {"ddg", u"duckduckgo.com"},
      {"duckduckgo", u"duckduckgo.com"},
      {"brave", u"search.brave.com"},
      {"ecosia", u"ecosia.org"},
      {"kagi", u"kagi.com"},
      {"startpage", u"startpage.com"},
  };
  const auto entry = std::ranges::find_if(kKeywords, [engine_id](const auto& engine) {
    return engine.first == engine_id;
  });
  if (entry == std::end(kKeywords)) {
    return JAAL_ERR_INVALID;
  }
  Profile* profile = window->browser()->GetProfile();
  auto* resolver =
      TemplateURLPrepopulateData::ResolverFactory::GetForProfile(profile);
  auto* service = TemplateURLServiceFactory::GetForProfile(profile);
  if (!resolver || !service) {
    return JAAL_ERR_INTERNAL;
  }
  if (!service->CanDefaultSearchProviderBeModifiedByUser()) {
    return JAAL_ERR_DENIED;
  }
  auto data = resolver->GetEngineFromFullList(entry->second);
  if (!data) {
    return JAAL_ERR_UNSUPPORTED;
  }
  // The full list includes choices Chrome did not add in this region. The
  // service persists a user selection before or after its keyword DB loads.
  // Reuse an existing entry so choosing it again keeps its local data.
  auto candidates = service->GetTemplateURLs();
  const auto existing = std::ranges::find(candidates, data->prepopulate_id,
                                          &TemplateURL::prepopulate_id);
  TemplateURL built_in(*data);
  TemplateURL* selected =
      existing != candidates.end() ? existing->get() : &built_in;
  if (selected != service->GetDefaultSearchProvider() &&
      !service->CanMakeDefault(selected)) {
    return JAAL_ERR_DENIED;
  }
  service->SetUserSelectedDefaultSearchProvider(selected);
  return JAAL_OK;
}

jaal_status Engine::SearchUrl(jaal_handle handle,
                             const char* query,
                             char* json,
                             uint32_t json_size,
                             uint32_t* out_size) {
  JAAL_CHECK_UI_THREAD();
  if (!query || !*query || !out_size) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  auto* service =
      TemplateURLServiceFactory::GetForProfile(window->browser()->GetProfile());
  if (!service) {
    return JAAL_ERR_INTERNAL;
  }
  const GURL url = service->GenerateSearchURLForDefaultSearchProvider(
      base::UTF8ToUTF16(query));
  if (!url.is_valid()) {
    return JAAL_ERR_DENIED;
  }
  const std::string text = base::WriteJson(base::Value(url.spec())).value();
  *out_size = text.size();
  if (!json) {
    return JAAL_OK;
  }
  if (json_size < text.size()) {
    return JAAL_ERR_INVALID;
  }
  std::copy(text.begin(), text.end(), json);
  return JAAL_OK;
}

jaal_status Engine::TabClose(jaal_handle handle) {
  JAAL_CHECK_UI_THREAD();
  tabs::TabInterface* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  tab->Close();
  return JAAL_OK;
}

jaal_status Engine::TabActivate(jaal_handle handle) {
  JAAL_CHECK_UI_THREAD();
  tabs::TabInterface* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  BrowserWindowInterface* browser = tab->GetBrowserWindowInterface();
  if (!browser) {
    return JAAL_ERR_GONE;
  }
  TabStripModel* model = browser->GetTabStripModel();
  model->ActivateTabAt(model->GetIndexOfTab(tab));
  return JAAL_OK;
}

jaal_status Engine::TabLoad(jaal_handle handle, const char* url) {
  JAAL_CHECK_UI_THREAD();
  if (!url) {
    return JAAL_ERR_INVALID;
  }
  tabs::TabInterface* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  const GURL gurl(url);
  if (!gurl.is_valid()) {
    return JAAL_ERR_INVALID;
  }
  content::NavigationController::LoadURLParams params(gurl);
  params.transition_type = ui::PAGE_TRANSITION_TYPED;
  tab->GetContents()->GetController().LoadURLWithParams(params);
  return JAAL_OK;
}

jaal_status Engine::SetShortcutFilter(jaal_shortcut_filter filter,
                                      void* user_data) {
  JAAL_CHECK_UI_THREAD();
  shortcut_filter_ = filter;
  shortcut_filter_user_data_ = user_data;
  return JAAL_OK;
}

jaal_status Engine::WindowSetPagePlacement(jaal_handle handle,
                                           jaal_placement placement) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  window->SetPagePlacement(placement);
  return JAAL_OK;
}

jaal_status Engine::WindowAttachView(jaal_handle handle,
                                     void* native_view,
                                     const jaal_view_options* options) {
  JAAL_CHECK_UI_THREAD();
  if (!native_view || !options ||
      options->struct_size < sizeof(jaal_view_options)) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  return window ? window->AttachView(native_view, *options) : JAAL_ERR_GONE;
}

jaal_status Engine::WindowAttachOverlay(jaal_handle handle, void* native_view) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  return window ? window->AttachOverlay(native_view) : JAAL_ERR_GONE;
}

jaal_status Engine::WindowAttachOverlayPopup(jaal_handle handle,
                                             void* native_view,
                                             const jaal_view_options* options,
                                             bool passive) {
  JAAL_CHECK_UI_THREAD();
  if (!native_view || !options ||
      options->struct_size < sizeof(jaal_view_options)) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  return window ? window->AttachView(native_view, *options, false, passive)
                : JAAL_ERR_GONE;
}

jaal_status Engine::WindowSetOverlayBlurs(jaal_handle handle,
                                          uint32_t pixel_width,
                                          uint32_t pixel_height,
                                          float scale,
                                          const jaal_overlay_blur* blurs,
                                          uint32_t count) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  if ((!blurs && count) || count > 32 || !std::isfinite(scale) || scale <= 0 ||
      pixel_width > 65535 || pixel_height > 65535) {
    return JAAL_ERR_INVALID;
  }
  // The UI lends count entries for the duration of the call.
  auto filters = count ? UNSAFE_BUFFERS(base::span(blurs, count))
                       : base::span<const jaal_overlay_blur>();
  for (const auto& blur : filters) {
    const float values[] = {blur.x,          blur.y,           blur.width,
                            blur.height,     blur.clip_x,      blur.clip_y,
                            blur.clip_width, blur.clip_height, blur.radius,
                            blur.sigma};
    if (std::ranges::any_of(values,
                            [](float value) {
                              return !std::isfinite(value) ||
                                     std::abs(value) > 65535;
                            }) ||
        blur.width <= 0 || blur.height <= 0 || blur.clip_width <= 0 ||
        blur.clip_height <= 0 || blur.radius < 0 || blur.sigma <= 0) {
      return JAAL_ERR_INVALID;
    }
  }
  window->SetOverlayBlurs(pixel_width, pixel_height, scale, filters);
  return JAAL_OK;
}

jaal_status Engine::WindowUpdateView(jaal_handle handle,
                                     void* native_view,
                                     const jaal_view_options* options) {
  JAAL_CHECK_UI_THREAD();
  if (!native_view || !options ||
      options->struct_size < sizeof(jaal_view_options)) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  return window ? window->UpdateView(native_view, *options) : JAAL_ERR_GONE;
}

jaal_status Engine::WindowDetachView(jaal_handle handle, void* native_view) {
  JAAL_CHECK_UI_THREAD();
  if (!native_view) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  return window ? window->DetachView(native_view) : JAAL_ERR_GONE;
}

jaal_status Engine::WindowFocusPage(jaal_handle handle) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  window->FocusPage();
  return JAAL_OK;
}

jaal_status Engine::WindowSetState(jaal_handle handle,
                                   jaal_window_state state) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  if (state < JAAL_WINDOW_NORMAL || state > JAAL_WINDOW_FULLSCREEN) {
    return JAAL_ERR_INVALID;
  }
  // Posted: a state change resizes the window at once, and the resize moves
  // the app's views, which must not happen while the app is inside this call.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<Engine> engine, jaal_handle handle,
                        jaal_window_state state) {
                       if (!engine) {
                         return;
                       }
                       if (JaalBrowserWindow* window =
                               engine->windows_.Get(handle)) {
                         window->SetState(state);
                       }
                     },
                     weak_factory_.GetWeakPtr(), handle, state));
  return JAAL_OK;
}

jaal_status Engine::WindowSetStyle(jaal_handle handle,
                                   const jaal_window_style* style) {
  JAAL_CHECK_UI_THREAD();
  if (!style || style->struct_size < sizeof(jaal_window_style)) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  window->SetStyle(*style);
  return JAAL_OK;
}

jaal_status Engine::TabMedia(jaal_handle handle, jaal_media_action action) {
  JAAL_CHECK_UI_THREAD();
  tabs::TabInterface* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  content::WebContents* contents = tab->GetContents();
  // The page's media session: what Chrome's global media controls and the
  // keyboard's media keys drive.
  using SuspendType = media_session::mojom::MediaSession::SuspendType;
  switch (action) {
    case JAAL_MEDIA_PAUSE:
      content::MediaSession::Get(contents)->Suspend(SuspendType::kUI);
      return JAAL_OK;
    case JAAL_MEDIA_PLAY:
      content::MediaSession::Get(contents)->Resume(SuspendType::kUI);
      return JAAL_OK;
    case JAAL_MEDIA_NEXT:
      content::MediaSession::Get(contents)->NextTrack();
      return JAAL_OK;
    case JAAL_MEDIA_MUTE:
    case JAAL_MEDIA_UNMUTE:
      contents->SetAudioMuted(action == JAAL_MEDIA_MUTE);
      // Chrome's own mute button tells the tab strip; this one does too, so
      // the app hears of it.
      PostEvent(TabStateEvent(tab, {0, 0}));
      return JAAL_OK;
  }
  return JAAL_ERR_INVALID;
}

jaal_status Engine::TabCommand(jaal_handle handle, jaal_tab_command command) {
  JAAL_CHECK_UI_THREAD();
  tabs::TabInterface* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  BrowserWindowInterface* browser = tab->GetBrowserWindowInterface();
  // Chrome's commands act on the window's active tab.
  if (!browser || !tab->IsActivated()) {
    return JAAL_ERR_INVALID;
  }
  int id = 0;
  switch (command) {
    case JAAL_TAB_RELOAD_HARD:
      id = IDC_RELOAD_BYPASSING_CACHE;
      break;
    case JAAL_TAB_ZOOM_IN:
      id = IDC_ZOOM_PLUS;
      break;
    case JAAL_TAB_ZOOM_OUT:
      id = IDC_ZOOM_MINUS;
      break;
    case JAAL_TAB_ZOOM_RESET:
      id = IDC_ZOOM_NORMAL;
      break;
    case JAAL_TAB_PRINT:
      id = IDC_PRINT;
      break;
    case JAAL_TAB_DEVTOOLS:
      id = IDC_DEV_TOOLS_TOGGLE;
      break;
    case JAAL_TAB_DEVTOOLS_CONSOLE:
      id = IDC_DEV_TOOLS_CONSOLE;
      break;
    case JAAL_TAB_DEVTOOLS_INSPECT:
      id = IDC_DEV_TOOLS_INSPECT;
      break;
    case JAAL_TAB_VIEW_SOURCE:
      id = IDC_VIEW_SOURCE;
      break;
    case JAAL_TAB_SAVE_PAGE:
      id = IDC_SAVE_PAGE;
      break;
    case JAAL_TAB_TASK_MANAGER:
      id = IDC_TASK_MANAGER_SHORTCUT;
      break;
  }
  if (id == 0) {
    return JAAL_ERR_INVALID;
  }
  // Chrome keeps each command's state up to date for the active tab: zoom
  // in stops at 500%, printing follows policy, view source needs a page
  // that has source.
  if (!chrome::IsCommandEnabled(browser, id)) {
    return JAAL_ERR_UNSUPPORTED;
  }
  chrome::ExecuteCommand(browser, id);
  return JAAL_OK;
}

WindowSuggestions& Engine::SuggestionsFor(JaalBrowserWindow* window) {
  std::unique_ptr<WindowSuggestions>& suggestions = suggestions_[window];
  if (!suggestions) {
    // Unretained: the window's entry, and with it the controller, goes in
    // OnWindowDestroyed() before the window does.
    suggestions = std::make_unique<WindowSuggestions>(
        window->browser()->GetProfile(),
        base::BindRepeating(&Engine::OnSuggestionsChanged,
                            base::Unretained(this), base::Unretained(window)),
        base::BindRepeating(&Engine::OnComposerCatalog, base::Unretained(this),
                            base::Unretained(window)),
        base::BindRepeating(&Engine::OnComposerHistoryCleared,
                            base::Unretained(this), base::Unretained(window)));
  }
  return *suggestions;
}

void Engine::OnComposerCatalog(JaalBrowserWindow* window, std::string json) {
  if (auto handle = windows_.Find(window)) {
    PendingEvent event = {.kind = JAAL_EVENT_COMPOSER_CATALOG};
    event.window = *handle;
    event.url = std::move(json);
    PostEvent(std::move(event));
  }
}

void Engine::OnComposerHistoryCleared(JaalBrowserWindow* window) {
  if (auto handle = windows_.Find(window)) {
    PendingEvent event = {.kind = JAAL_EVENT_COMPOSER_HISTORY_CLEARED};
    event.window = *handle;
    PostEvent(std::move(event));
  }
}

jaal_status Engine::RefreshComposer(jaal_handle handle) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  if (window->browser()->GetProfile()->IsOffTheRecord()) {
    return JAAL_ERR_DENIED;
  }
  SuggestionsFor(window).RefreshComposer();
  return JAAL_OK;
}

jaal_status Engine::SuggestStart(jaal_handle handle,
                                 const char* text,
                                 uint32_t cursor,
                                 uint8_t prevent_inline) {
  JAAL_CHECK_UI_THREAD();
  if (!text) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  // The controller reports its first results from inside Start(); the
  // event that follows is posted, so the app never hears of it mid-call.
  SuggestionsFor(window).Start(text, cursor, prevent_inline != 0);
  return JAAL_OK;
}

jaal_status Engine::SuggestStop(jaal_handle handle) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  if (auto it = suggestions_.find(window); it != suggestions_.end()) {
    it->second->Stop();
  }
  return JAAL_OK;
}

jaal_status Engine::SuggestionsList(jaal_handle handle,
                                    char* json,
                                    uint32_t json_size,
                                    uint32_t* out_size) {
  JAAL_CHECK_UI_THREAD();
  if (!out_size) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  auto it = suggestions_.find(window);
  const std::string text =
      it == suggestions_.end()
          ? std::string(R"({"text":"","done":true,"matches":[]})")
          : base::WriteJson(it->second->List()).value_or("{}");
  *out_size = static_cast<uint32_t>(text.size());
  if (!json) {
    return JAAL_OK;
  }
  if (json_size < text.size()) {
    return JAAL_ERR_INVALID;
  }
  std::copy(text.begin(), text.end(), json);
  return JAAL_OK;
}

// Import ----------------------------------------------------------------

namespace {

// Copies `text` out as extensions_list describes: the size always, the bytes
// when the buffer is there and big enough.
jaal_status CopyJson(const std::string& text,
                     char* json,
                     uint32_t json_size,
                     uint32_t* out_size) {
  if (!out_size) {
    return JAAL_ERR_INVALID;
  }
  *out_size = static_cast<uint32_t>(text.size());
  if (!json) {
    return JAAL_OK;
  }
  if (json_size < text.size()) {
    return JAAL_ERR_INVALID;
  }
  std::copy(text.begin(), text.end(), json);
  return JAAL_OK;
}

}  // namespace

Importer& Engine::ImporterInstance() {
  if (!importer_) {
    importer_ = std::make_unique<Importer>(
        base::BindRepeating(
            [](base::WeakPtr<Engine> engine) {
              if (engine) {
                engine->PostEvent({.kind = JAAL_EVENT_IMPORT_SOURCES});
              }
            },
            weak_factory_.GetWeakPtr()),
        base::BindRepeating(&Engine::OnImportProgress,
                            weak_factory_.GetWeakPtr()));
  }
  return *importer_;
}

void Engine::OnImportProgress() {
  if (import_event_pending_) {
    return;
  }
  import_event_pending_ = true;
  PostEvent({.kind = JAAL_EVENT_IMPORT_PROGRESS});
}

Profile* Engine::ImportProfile(jaal_handle handle) {
  Profile* profile = nullptr;
  if (handle.slot == 0 && handle.generation == 0) {
    profile = ProfileManager::GetLastUsedProfileAllowedByPolicy();
  } else if (JaalBrowserWindow* window = windows_.Get(handle)) {
    profile = window->browser()->GetProfile();
  }
  // So an import stops when its profile goes away.
  if (profile && !profile_observations_.IsObservingSource(profile)) {
    profile_observations_.AddObservation(profile);
  }
  return profile;
}

jaal_status Engine::ImportScan() {
  JAAL_CHECK_UI_THREAD();
  ImporterInstance().Scan();
  return JAAL_OK;
}

jaal_status Engine::ImportSources(char* json,
                                  uint32_t json_size,
                                  uint32_t* out_size) {
  JAAL_CHECK_UI_THREAD();
  const base::DictValue* sources =
      importer_ ? importer_->sources() : nullptr;
  if (!sources) {
    return out_size ? JAAL_ERR_CANCELLED : JAAL_ERR_INVALID;
  }
  return CopyJson(base::WriteJson(*sources).value_or("{}"), json, json_size,
                  out_size);
}

jaal_status Engine::ImportStart(jaal_handle window, const char* request) {
  JAAL_CHECK_UI_THREAD();
  if (!request) {
    return JAAL_ERR_INVALID;
  }
  Profile* profile = ImportProfile(window);
  if (!profile) {
    return JAAL_ERR_GONE;
  }
  return ImporterInstance().Start(profile, request);
}

jaal_status Engine::ImportPasswordsCsv(jaal_handle window, const char* path) {
  JAAL_CHECK_UI_THREAD();
  if (!path || !*path) {
    return JAAL_ERR_INVALID;
  }
  Profile* profile = ImportProfile(window);
  if (!profile) {
    return JAAL_ERR_GONE;
  }
  return ImporterInstance().StartPasswordsCsv(
      profile, base::FilePath::FromUTF8Unsafe(path));
}

jaal_status Engine::ImportStatus(char* json,
                                 uint32_t json_size,
                                 uint32_t* out_size) {
  JAAL_CHECK_UI_THREAD();
  const std::string text =
      importer_ ? base::WriteJson(importer_->Status()).value_or("{}")
                : std::string(R"({"state":"idle"})");
  return CopyJson(text, json, json_size, out_size);
}

void Engine::OnSuggestionsChanged(JaalBrowserWindow* window) {
  if (!suggestions_event_pending_.insert(window).second) {
    return;
  }
  PendingEvent event = {.kind = JAAL_EVENT_SUGGESTIONS};
  event.window = windows_.Find(window).value_or(jaal_handle{0, 0});
  PostEvent(std::move(event));
}

void Engine::OnCloseWithDownloads(JaalBrowserWindow* window,
                                  int download_count) {
  PendingEvent event = {.kind = JAAL_EVENT_CLOSE_WITH_DOWNLOADS};
  event.window = windows_.Find(window).value_or(jaal_handle{0, 0});
  event.download_count = download_count;
  PostEvent(std::move(event));
}

jaal_status Engine::WindowConfirmClose(jaal_handle handle, uint8_t close) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  return window->AnswerCloseWithDownloads(close != 0) ? JAAL_OK
                                                      : JAAL_ERR_INVALID;
}

jaal_status Engine::WindowSetPaint(jaal_handle handle,
                                   const jaal_window_paint* paint) {
  JAAL_CHECK_UI_THREAD();
  if (!paint || paint->struct_size < sizeof(jaal_window_paint) ||
      paint->layer_count > JAAL_PAINT_MAX_LAYERS) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  window->SetPaint(*paint);
  return JAAL_OK;
}

jaal_status Engine::TabNavigate(jaal_handle handle, jaal_nav_action action) {
  JAAL_CHECK_UI_THREAD();
  tabs::TabInterface* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  content::WebContents* contents = tab->GetContents();
  content::NavigationController& controller = contents->GetController();
  switch (action) {
    case JAAL_NAV_BACK:
      if (!controller.CanGoBack()) {
        return JAAL_ERR_INVALID;
      }
      controller.GoBack();
      return JAAL_OK;
    case JAAL_NAV_FORWARD:
      if (!controller.CanGoForward()) {
        return JAAL_ERR_INVALID;
      }
      controller.GoForward();
      return JAAL_OK;
    case JAAL_NAV_RELOAD:
      controller.Reload(content::ReloadType::NORMAL, /*check_for_repost=*/true);
      return JAAL_OK;
    case JAAL_NAV_STOP:
      contents->Stop();
      return JAAL_OK;
  }
  return JAAL_ERR_INVALID;
}

jaal_status Engine::WindowBeginDrag(jaal_handle handle) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  window->BeginDrag();
  return JAAL_OK;
}

jaal_status Engine::ImageCopy(uint32_t id,
                              int32_t* out_width,
                              int32_t* out_height,
                              uint8_t* pixels,
                              uint32_t pixels_size) {
  JAAL_CHECK_UI_THREAD();
  if (!out_width || !out_height) {
    return JAAL_ERR_INVALID;
  }
  auto it = images_.find(id);
  if (it == images_.end()) {
    return JAAL_ERR_GONE;
  }
  const SkBitmap& bitmap = it->second;
  *out_width = bitmap.width();
  *out_height = bitmap.height();
  if (!pixels) {
    return JAAL_OK;
  }
  const size_t row_bytes = static_cast<size_t>(bitmap.width()) * 4;
  if (pixels_size < row_bytes * bitmap.height()) {
    return JAAL_ERR_INVALID;
  }
  // Skia converts from whatever the favicon is stored as. Straight alpha,
  // because that is what the app's image decoders hand its toolkit too.
  const SkImageInfo info =
      SkImageInfo::Make(bitmap.width(), bitmap.height(), kBGRA_8888_SkColorType,
                        kUnpremul_SkAlphaType);
  return bitmap.readPixels(info, pixels, row_bytes, 0, 0) ? JAAL_OK
                                                          : JAAL_ERR_INTERNAL;
}

jaal_status Engine::TabFaviconCopy(jaal_handle handle,
                                   uint32_t id,
                                   uint8_t* png,
                                   uint32_t png_size,
                                   uint32_t* out_size) {
  JAAL_CHECK_UI_THREAD();
  if (!out_size || !id) {
    return JAAL_ERR_INVALID;
  }
  auto* tab = tabs_.Get(handle);
  if (!tab || FaviconImageFor(tab) != id) {
    return JAAL_ERR_GONE;
  }
  auto& known = favicons_.at(tab);
  if (known.png.empty()) {
    auto* driver =
        favicon::ContentFaviconDriver::FromWebContents(tab->GetContents());
    // Keep one high-DPI representation for GPUI. The older raw image API
    // continues to supply the exact scale of the tab's window.
    const auto image = driver->GetFavicon();
    const SkBitmap& bitmap =
        image.AsImageSkia().GetRepresentation(2.f).GetBitmap();
    auto encoded = gfx::PNGCodec::FastEncodeBGRASkBitmap(bitmap, false);
    if (!encoded) {
      return JAAL_ERR_INTERNAL;
    }
    known.png = std::move(*encoded);
  }
  *out_size = static_cast<uint32_t>(known.png.size());
  if (png) {
    if (png_size < known.png.size()) {
      return JAAL_ERR_INVALID;
    }
    // SAFETY: the caller supplies png_size writable bytes, checked above.
    UNSAFE_BUFFERS(base::span(png, known.png.size())).copy_from(known.png);
  }
  return JAAL_OK;
}

jaal_status Engine::RequestPageFavicon(jaal_handle handle, const char* url) {
  JAAL_CHECK_UI_THREAD();
  if (!url) {
    return JAAL_ERR_INVALID;
  }
  const GURL page(url);
  if (!page.is_valid() || !page.SchemeIsHTTPOrHTTPS()) {
    return JAAL_ERR_INVALID;
  }
  auto* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  Profile* profile = window->browser()->GetProfile();
  if (profile->IsOffTheRecord()) {
    return JAAL_ERR_UNSUPPORTED;
  }
  auto* service = FaviconServiceFactory::GetForProfile(
      profile, ServiceAccessType::IMPLICIT_ACCESS);
  if (!service) {
    return JAAL_ERR_UNSUPPORTED;
  }
  const auto task = service->GetRawFaviconForPageURL(
      page, {favicon_base::IconType::kFavicon}, 64, /*fallback_to_host=*/false,
      base::BindOnce(
          [](base::WeakPtr<Engine> engine, jaal_handle window, std::string url,
             const favicon_base::FaviconRawBitmapResult& result) {
            if (engine && engine->windows_.Get(window)) {
              engine->PostEvent({
                  .kind = JAAL_EVENT_PAGE_FAVICON,
                  .window = window,
                  .url = std::move(url),
                  .favicon_png =
                      result.is_valid() ? result.bitmap_data : nullptr,
              });
            }
          },
          weak_factory_.GetWeakPtr(), handle, std::string(url)),
      &favicon_requests_);
  return task == base::CancelableTaskTracker::kBadTaskId ? JAAL_ERR_UNSUPPORTED
                                                        : JAAL_OK;
}

// Tab order and the profile folder -----------------------------------------

jaal_status Engine::TabMove(jaal_handle handle, int32_t index) {
  JAAL_CHECK_UI_THREAD();
  if (index < 0) {
    return JAAL_ERR_INVALID;
  }
  tabs::TabInterface* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  BrowserWindowInterface* browser = tab->GetBrowserWindowInterface();
  if (!browser) {
    return JAAL_ERR_GONE;
  }
  TabStripModel* strip = browser->GetTabStripModel();
  const int from = strip->GetIndexOfTab(tab);
  if (from == TabStripModel::kNoTab) {
    return JAAL_ERR_GONE;
  }
  const int to = std::min(index, strip->count() - 1);
  if (to != from) {
    strip->MoveWebContentsAt(from, to, /*select_after_move=*/false);
  }
  return JAAL_OK;
}

// Find in page ------------------------------------------------------------

jaal_status Engine::TabFind(jaal_handle handle,
                            const char* text,
                            bool forward,
                            bool match_case) {
  JAAL_CHECK_UI_THREAD();
  if (!text) {
    return JAAL_ERR_INVALID;
  }
  tabs::TabInterface* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  // Chrome makes the helper for every tab (TabHelpers).
  auto* helper =
      find_in_page::FindTabHelper::FromWebContents(tab->GetContents());
  if (!helper) {
    return JAAL_ERR_INTERNAL;
  }
  if (!find_observations_.IsObservingSource(helper)) {
    find_observations_.AddObservation(helper);
  }
  // What Chrome's find bar controller marks before a search: Chrome asks it
  // when deciding whether a navigation or a key should end the search.
  helper->set_find_ui_active(true);
  helper->StartFinding(base::UTF8ToUTF16(text), forward, match_case,
                       /*find_match=*/true);
  return JAAL_OK;
}

jaal_status Engine::TabFindStop(jaal_handle handle) {
  JAAL_CHECK_UI_THREAD();
  tabs::TabInterface* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  auto* helper =
      find_in_page::FindTabHelper::FromWebContents(tab->GetContents());
  if (!helper) {
    return JAAL_ERR_INTERNAL;
  }
  helper->set_find_ui_active(false);
  helper->StopFinding(find_in_page::SelectionAction::kKeep);
  if (find_observations_.IsObservingSource(helper)) {
    find_observations_.RemoveObservation(helper);
  }
  return JAAL_OK;
}

jaal_status Engine::WindowSetPromptAnchor(jaal_handle handle,
                                          jaal_rect anchor) {
  JAAL_CHECK_UI_THREAD();
  if (anchor.width < 0 || anchor.height < 0) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  window->SetPromptAnchor(
      gfx::Rect(anchor.x, anchor.y, anchor.width, anchor.height));
  return JAAL_OK;
}

void Engine::OnFindResultAvailable(content::WebContents* web_contents) {
  tabs::TabInterface* tab =
      tabs::TabInterface::MaybeGetFromContents(web_contents);
  const std::optional<jaal_handle> handle =
      tab ? tabs_.Find(tab) : std::nullopt;
  auto* helper = find_in_page::FindTabHelper::FromWebContents(web_contents);
  if (!handle || !helper) {
    return;
  }
  const find_in_page::FindNotificationDetails& result = helper->find_result();
  PostEvent({.kind = JAAL_EVENT_FIND_RESULT,
             .tab = *handle,
             .find_matches = result.number_of_matches(),
             .find_active = std::max(result.active_match_ordinal(), 0),
             .find_final = result.final_update()});
}

void Engine::OnFindTabHelperDestroyed(find_in_page::FindTabHelper* helper) {
  find_observations_.RemoveObservation(helper);
}

jaal_status Engine::WindowProfileDir(jaal_handle handle,
                                     char* path,
                                     uint32_t path_size,
                                     uint32_t* out_size) {
  JAAL_CHECK_UI_THREAD();
  if (!out_size) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  const std::string utf8 = window->browser()->GetProfile()->GetPath().AsUTF8Unsafe();
  *out_size = static_cast<uint32_t>(utf8.size());
  if (!path) {
    return JAAL_OK;
  }
  if (path_size < utf8.size()) {
    return JAAL_ERR_INVALID;
  }
  std::copy(utf8.begin(), utf8.end(), path);
  return JAAL_OK;
}

// Closed tabs and the last session ----------------------------------------

jaal_status Engine::TabRestoreClosed(jaal_handle handle) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  sessions::TabRestoreService* service =
      TabRestoreServiceFactory::GetForProfile(window->browser()->GetProfile());
  if (!service) {
    return JAAL_ERR_UNSUPPORTED;
  }
  if (service->IsLoaded()) {
    return RestoreMostRecentClosed(window, service) ? JAAL_OK
                                                    : JAAL_ERR_CANCELLED;
  }
  // Chrome reads the closed tabs from disk on the first ask. The last window
  // to ask gets them.
  waiting_for_closed_tabs_[service] = handle;
  if (!tab_restore_observations_.IsObservingSource(service)) {
    tab_restore_observations_.AddObservation(service);
  }
  service->LoadTabsFromLastSession();
  return JAAL_OK;
}

void Engine::TabRestoreServiceLoaded(sessions::TabRestoreService* service) {
  auto waiting = waiting_for_closed_tabs_.find(service);
  if (waiting == waiting_for_closed_tabs_.end()) {
    return;
  }
  const jaal_handle handle = waiting->second;
  waiting_for_closed_tabs_.erase(waiting);
  tab_restore_observations_.RemoveObservation(service);
  if (JaalBrowserWindow* window = windows_.Get(handle)) {
    RestoreMostRecentClosed(window, service);
  }
}

void Engine::TabRestoreServiceDestroyed(sessions::TabRestoreService* service) {
  waiting_for_closed_tabs_.erase(service);
  tab_restore_observations_.RemoveObservation(service);
}

bool Engine::RestoreMostRecentClosed(JaalBrowserWindow* window,
                                     sessions::TabRestoreService* service) {
  if (service->entries().empty()) {
    return false;
  }
  sessions::LiveTabContext* context =
      BrowserLiveTabContext::From(window->browser());
  CHECK(context);
  const sessions::tab_restore::Entry& entry = *service->entries().front();
  switch (entry.type) {
    case sessions::tab_restore::Type::TAB: {
      // Chrome puts a tab back in the window it was closed from, and opens a
      // new window for it when that one is gone. The app draws only windows
      // it made, so a tab from elsewhere comes to the end of this one.
      const auto& tab = static_cast<const sessions::tab_restore::Tab&>(entry);
      const bool from_here =
          !tab.browser_id || tab.browser_id == context->GetSessionID().id();
      service->RestoreEntryById(
          context, entry.id,
          from_here ? WindowOpenDisposition::UNKNOWN
                    : WindowOpenDisposition::NEW_FOREGROUND_TAB);
      return true;
    }
    case sessions::tab_restore::Type::WINDOW: {
      // Restoring the window's own ID would open a new window. Each tab
      // comes back by its own ID instead, the one that was selected in front.
      const auto& closed =
          static_cast<const sessions::tab_restore::Window&>(entry);
      const int count = static_cast<int>(closed.tabs.size());
      const int selected =
          closed.selected_tab_index >= 0 && closed.selected_tab_index < count
              ? closed.selected_tab_index
              : 0;
      // Each restore changes the entry, so only the IDs are kept.
      std::vector<SessionID> ids;
      for (const auto& tab : closed.tabs) {
        ids.push_back(tab->id);
      }
      for (int i = 0; i < count; ++i) {
        service->RestoreEntryById(
            context, ids[i],
            i == selected ? WindowOpenDisposition::NEW_FOREGROUND_TAB
                          : WindowOpenDisposition::NEW_BACKGROUND_TAB);
      }
      return true;
    }
    case sessions::tab_restore::Type::GROUP:
    case sessions::tab_restore::Type::SPLIT:
      // A group always comes back into `context`. The disposition keeps a
      // split's first tab out of the window lookup the TAB case avoids.
      service->RestoreEntryById(context, entry.id,
                                WindowOpenDisposition::NEW_FOREGROUND_TAB);
      return true;
  }
  NOTREACHED();
}

jaal_status Engine::WindowRestoreSession(jaal_handle handle) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  Profile* profile = window->browser()->GetProfile();
  if (profile->IsOffTheRecord()) {
    return JAAL_ERR_UNSUPPORTED;
  }
  if (profile->restored_last_session() ||
      restoring_sessions_.contains(profile)) {
    return JAAL_ERR_CANCELLED;
  }
  if (!SessionServiceFactory::GetForProfileForSessionRestore(profile)) {
    return JAAL_ERR_UNSUPPORTED;
  }
  auto startup = SessionStartupPref::GetStartupPref(profile);
  // Preserve jaal's existing default for a profile without an explicit
  // Chrome choice. Chrome also uses this pref to keep session cookies.
  if (SessionStartupPref::TypeIsDefault(profile->GetPrefs())) {
    startup.type = SessionStartupPref::LAST;
    SessionStartupPref::SetStartupPref(profile, startup);
  }
  if (!startup.ShouldRestoreLastSession()) {
    if (startup.ShouldOpenUrls() && !startup.urls.empty()) {
      bool foreground = true;
      for (const auto& url : startup.urls) {
        jaal_handle tab;
        if (TabOpen(handle, url.spec().c_str(), foreground, &tab) == JAAL_OK) {
          foreground = false;
        }
      }
      if (!foreground) {
        PostEvent({.kind = JAAL_EVENT_SESSION_RESTORED, .window = handle});
        return JAAL_OK;
      }
    }
    return JAAL_ERR_CANCELLED;
  }
  restoring_sessions_[profile] = handle;
  if (!profile_observations_.IsObservingSource(profile)) {
    profile_observations_.AddObservation(profile);
  }
  // Asynchronous: Chrome reads the session from disk on another thread, and
  // OnSessionRestored follows.
  SessionRestore::RestoreSession(profile, window->browser(),
                                 SessionRestore::RESTORE_BROWSER,
                                 startup.ShouldOpenUrls()
                                     ? startup.ToStartupTabs()
                                     : StartupTabs());
  return JAAL_OK;
}

void Engine::OnSessionRestored(Profile* profile, int tab_count) {
  auto restoring = restoring_sessions_.find(profile);
  if (restoring == restoring_sessions_.end()) {
    return;
  }
  const jaal_handle window = restoring->second;
  restoring_sessions_.erase(restoring);
  // Posted after the restored tabs' insert events, so it arrives after them.
  PostEvent({.kind = JAAL_EVENT_SESSION_RESTORED, .window = window});
}

// Extensions --------------------------------------------------------------

ProfileExtensions& Engine::ExtensionsFor(Profile* profile) {
  std::unique_ptr<ProfileExtensions>& extensions = extensions_[profile];
  if (!extensions) {
    extensions = std::make_unique<ProfileExtensions>(
        profile, base::BindRepeating(&Engine::OnExtensionsChanged,
                                     weak_factory_.GetWeakPtr()));
    if (!profile_observations_.IsObservingSource(profile)) {
      profile_observations_.AddObservation(profile);
    }
  }
  return *extensions;
}

void Engine::OnProfileWillBeDestroyed(Profile* profile) {
  pref_registrars_.erase(profile);
  extensions_.erase(profile);
  downloads_.erase(profile);
  if (importer_) {
    importer_->OnProfileWillBeDestroyed(profile);
  }
  restoring_sessions_.erase(profile);
  profile_observations_.RemoveObservation(profile);
}

void Engine::OnExtensionsChanged() {
  if (extensions_event_pending_) {
    return;
  }
  extensions_event_pending_ = true;
  PostEvent({.kind = JAAL_EVENT_EXTENSIONS_CHANGED});
}

// Downloads ---------------------------------------------------------------

ProfileDownloads& Engine::DownloadsFor(Profile* profile) {
  std::unique_ptr<ProfileDownloads>& downloads = downloads_[profile];
  if (!downloads) {
    downloads = std::make_unique<ProfileDownloads>(
        profile,
        base::BindRepeating(&Engine::OnDownloadsChanged,
                            weak_factory_.GetWeakPtr()),
        base::BindRepeating(&Engine::OnDownloadStarted,
                            weak_factory_.GetWeakPtr(), profile));
    if (!profile_observations_.IsObservingSource(profile)) {
      profile_observations_.AddObservation(profile);
    }
  }
  return *downloads;
}

void Engine::OnDownloadsChanged() {
  if (downloads_event_pending_) {
    return;
  }
  downloads_event_pending_ = true;
  PostEvent({.kind = JAAL_EVENT_DOWNLOADS_CHANGED});
}

void Engine::OnDownloadStarted(Profile* profile) {
  // The profile's active window, or else any of its windows, as Chrome
  // picks one for its bubble.
  JaalBrowserWindow* target = nullptr;
  for (JaalBrowserWindow* window : windows_.All()) {
    if (window->browser()->GetProfile() == profile &&
        (!target || window->IsActive())) {
      target = window;
    }
  }
  if (target) {
    PostEvent({.kind = JAAL_EVENT_DOWNLOAD_STARTED,
               .window = windows_.Find(target).value()});
  }
}

jaal_status Engine::DownloadsList(jaal_handle handle,
                                  char* json,
                                  uint32_t json_size,
                                  uint32_t* out_size) {
  JAAL_CHECK_UI_THREAD();
  if (!out_size) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  const std::string text =
      base::WriteJson(DownloadsFor(window->browser()->GetProfile()).List())
          .value_or("[]");
  *out_size = static_cast<uint32_t>(text.size());
  if (!json) {
    return JAAL_OK;
  }
  if (json_size < text.size()) {
    return JAAL_ERR_INVALID;
  }
  std::copy(text.begin(), text.end(), json);
  return JAAL_OK;
}

jaal_status Engine::DownloadAct(jaal_handle handle,
                                uint32_t id,
                                jaal_download_action action) {
  JAAL_CHECK_UI_THREAD();
  if (action < JAAL_DOWNLOAD_OPEN || action > JAAL_DOWNLOAD_REMOVE) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  return DownloadsFor(window->browser()->GetProfile()).Act(id, action)
             ? JAAL_OK
             : JAAL_ERR_INVALID;
}

jaal_status Engine::ExtensionsList(jaal_handle handle,
                                   char* json,
                                   uint32_t json_size,
                                   uint32_t* out_size) {
  JAAL_CHECK_UI_THREAD();
  if (!out_size) {
    return JAAL_ERR_INVALID;
  }
  tabs::TabInterface* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  content::WebContents* contents = tab->GetContents();
  Profile* profile =
      Profile::FromBrowserContext(contents->GetBrowserContext());
  float scale = 1.0f;
  if (BrowserWindowInterface* browser = tab->GetBrowserWindowInterface()) {
    if (JaalBrowserWindow* window = JaalBrowserWindow::FromBrowser(browser)) {
      scale = window->GetScale();
    }
  }
  base::ListValue list;
  for (const ExtensionEntry& entry : ExtensionsFor(profile).List(contents)) {
    uint32_t icon = 0;
    if (!entry.icon.IsEmpty()) {
      const SkBitmap& bitmap =
          entry.icon.AsImageSkia().GetRepresentation(scale).GetBitmap();
      if (!bitmap.drawsNothing()) {
        icon = StoreImage(extension_icons_[entry.id], bitmap);
      }
    }
    list.Append(
        base::DictValue()
            .Set("id", entry.id)
            .Set("name", entry.name)
            .Set("title", entry.title)
            .Set("badge", entry.badge)
            .Set("badge_color",
                 base::StringPrintf("#%02x%02x%02x",
                                    SkColorGetR(entry.badge_color),
                                    SkColorGetG(entry.badge_color),
                                    SkColorGetB(entry.badge_color)))
            .Set("pinned", entry.pinned)
            .Set("enabled", entry.enabled)
            // Image IDs count up from 1 and stay well inside an int.
            .Set("icon", static_cast<int>(icon)));
  }
  const std::string text = base::WriteJson(list).value_or("[]");
  *out_size = static_cast<uint32_t>(text.size());
  if (!json) {
    return JAAL_OK;
  }
  if (json_size < text.size()) {
    return JAAL_ERR_INVALID;
  }
  std::copy(text.begin(), text.end(), json);
  return JAAL_OK;
}

jaal_status Engine::ExtensionSetPinned(jaal_handle handle,
                                       const char* extension_id,
                                       uint8_t pinned) {
  JAAL_CHECK_UI_THREAD();
  if (!extension_id) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  Profile* profile = window->browser()->GetProfile();
  return ExtensionsFor(profile).SetPinned(extension_id, pinned != 0)
             ? JAAL_OK
             : JAAL_ERR_INVALID;
}

jaal_status Engine::ExtensionRunAction(jaal_handle handle,
                                       const char* extension_id,
                                       jaal_rect anchor) {
  JAAL_CHECK_UI_THREAD();
  if (!extension_id || anchor.width < 0 || anchor.height < 0) {
    return JAAL_ERR_INVALID;
  }
  tabs::TabInterface* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  if (!tab->IsActivated()) {
    return JAAL_ERR_INVALID;
  }
  BrowserWindowInterface* browser = tab->GetBrowserWindowInterface();
  JaalBrowserWindow* window =
      browser ? JaalBrowserWindow::FromBrowser(browser) : nullptr;
  if (!window) {
    return JAAL_ERR_GONE;
  }
  content::WebContents* contents = tab->GetContents();
  Profile* profile =
      Profile::FromBrowserContext(contents->GetBrowserContext());
  const extensions::Extension* extension =
      extensions::ExtensionRegistry::Get(profile)
          ->enabled_extensions()
          .GetByID(extension_id);
  if (!extension) {
    return JAAL_ERR_INVALID;
  }
  extensions::ExtensionAction* action =
      extensions::ExtensionActionManager::Get(profile)->GetExtensionAction(
          *extension);
  extensions::ExtensionActionRunner* runner =
      extensions::ExtensionActionRunner::GetForWebContents(contents);
  if (!action || !runner) {
    return JAAL_ERR_INTERNAL;
  }
  // The user clicked the extension's button, so it gets the tab, as in
  // Chrome. This runs the extension's click handler when it has no popup.
  switch (runner->RunAction(extension, /*grant_tab_permissions=*/true)) {
    case extensions::ExtensionAction::ShowAction::kNone:
      return JAAL_OK;
    case extensions::ExtensionAction::ShowAction::kToggleSidePanel:
      return JAAL_ERR_UNSUPPORTED;
    case extensions::ExtensionAction::ShowAction::kShowPopup:
      break;
  }
  const GURL url =
      action->GetPopupUrl(sessions::SessionTabHelper::IdForTab(contents).id());
  std::unique_ptr<extensions::ExtensionViewHost> host =
      extensions::ExtensionViewHostFactory::CreatePopupHost(*extension, url,
                                                            browser);
  if (!host) {
    return JAAL_ERR_INTERNAL;
  }
  // Posted: the popup takes activation from the window, and the window
  // messages that sends would reach the app's own views while the app is
  // inside this call.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE,
      base::BindOnce(
          [](base::WeakPtr<Engine> engine, jaal_handle window_handle,
             std::unique_ptr<extensions::ExtensionViewHost> host,
             gfx::Rect anchor) {
            if (!engine) {
              return;
            }
            if (JaalBrowserWindow* window =
                    engine->windows_.Get(window_handle)) {
              window->ShowExtensionPopup(std::move(host), anchor);
            }
          },
          weak_factory_.GetWeakPtr(), windows_.Find(window).value(),
          std::move(host),
          gfx::Rect(anchor.x, anchor.y, anchor.width, anchor.height)));
  return JAAL_OK;
}

bool Engine::RunExtensionActionShortcut(JaalBrowserWindow* window,
                                        const ui::Accelerator& accelerator) {
  BrowserWindowInterface* browser = window->browser();
  tabs::TabInterface* tab = browser->GetTabStripModel()->GetActiveTab();
  const std::optional<jaal_handle> handle =
      tab ? tabs_.Find(tab) : std::nullopt;
  if (!handle) {
    return false;
  }
  Profile* profile = browser->GetProfile();
  extensions::CommandService* commands =
      extensions::CommandService::Get(profile);
  for (const scoped_refptr<const extensions::Extension>& extension :
       extensions::ExtensionRegistry::Get(profile)->enabled_extensions()) {
    const extensions::ActionInfo* info =
        extensions::ActionInfo::GetExtensionActionInfo(extension.get());
    extensions::Command command;
    if (!info ||
        !commands->GetExtensionActionCommand(
            extension->id(), info->type, extensions::CommandService::ACTIVE,
            &command, /*active=*/nullptr) ||
        command.accelerator() != accelerator) {
      continue;
    }
    const gfx::Rect anchor = window->GetPromptAnchor();
    return ExtensionRunAction(*handle, extension->id().c_str(),
                              {anchor.x(), anchor.y(), anchor.width(),
                               anchor.height()}) == JAAL_OK;
  }
  return false;
}

namespace {

jaal_status ApiSetEventSink(jaal_event_sink sink, void* user_data) {
  ScopedApiCall call;
  return Engine::Get().SetEventSink(sink, user_data);
}
jaal_status ApiQuit() {
  ScopedApiCall call;
  return Engine::Get().Quit();
}
jaal_status ApiWindowCreate(jaal_handle* out_window) {
  ScopedApiCall call;
  return Engine::Get().WindowCreate(out_window);
}
jaal_status ApiWindowClose(jaal_handle window) {
  ScopedApiCall call;
  return Engine::Get().WindowClose(window);
}
jaal_status ApiWindowNativeHandle(jaal_handle window, void** out_handle) {
  ScopedApiCall call;
  return Engine::Get().WindowNativeHandle(window, out_handle);
}
jaal_status ApiWindowSetPageRect(jaal_handle window, jaal_rect rect) {
  ScopedApiCall call;
  return Engine::Get().WindowSetPageRect(window, rect);
}
jaal_status ApiTabOpen(jaal_handle window,
                       const char* url,
                       uint8_t foreground,
                       jaal_handle* out_tab) {
  ScopedApiCall call;
  return Engine::Get().TabOpen(window, url, foreground, out_tab);
}
jaal_status ApiTabClose(jaal_handle tab) {
  ScopedApiCall call;
  return Engine::Get().TabClose(tab);
}
jaal_status ApiTabActivate(jaal_handle tab) {
  ScopedApiCall call;
  return Engine::Get().TabActivate(tab);
}
jaal_status ApiTabLoad(jaal_handle tab, const char* url) {
  ScopedApiCall call;
  return Engine::Get().TabLoad(tab, url);
}
jaal_status ApiSetShortcutFilter(jaal_shortcut_filter filter,
                                 void* user_data) {
  ScopedApiCall call;
  return Engine::Get().SetShortcutFilter(filter, user_data);
}
jaal_status ApiWindowSetPagePlacement(jaal_handle window,
                                      jaal_placement placement) {
  ScopedApiCall call;
  return Engine::Get().WindowSetPagePlacement(window, placement);
}
jaal_status ApiWindowAttachView(jaal_handle window,
                                void* native_view,
                                const jaal_view_options* options) {
  ScopedApiCall call;
  return Engine::Get().WindowAttachView(window, native_view, options);
}
jaal_status ApiWindowAttachOverlay(jaal_handle window, void* native_view) {
  ScopedApiCall call;
  return Engine::Get().WindowAttachOverlay(window, native_view);
}
jaal_status ApiWindowAttachOverlayPopup(jaal_handle window,
                                        void* native_view,
                                        const jaal_view_options* options,
                                        uint8_t passive) {
  ScopedApiCall call;
  return Engine::Get().WindowAttachOverlayPopup(window, native_view, options,
                                                passive != 0);
}
jaal_status ApiWindowSetOverlayBlurs(jaal_handle window,
                                     uint32_t pixel_width,
                                     uint32_t pixel_height,
                                     float scale,
                                     const jaal_overlay_blur* blurs,
                                     uint32_t count) {
  ScopedApiCall call;
  return Engine::Get().WindowSetOverlayBlurs(window, pixel_width, pixel_height,
                                             scale, blurs, count);
}
jaal_status ApiWindowUpdateView(jaal_handle window,
                                void* native_view,
                                const jaal_view_options* options) {
  ScopedApiCall call;
  return Engine::Get().WindowUpdateView(window, native_view, options);
}
jaal_status ApiWindowDetachView(jaal_handle window, void* native_view) {
  ScopedApiCall call;
  return Engine::Get().WindowDetachView(window, native_view);
}
jaal_status ApiWindowFocusPage(jaal_handle window) {
  ScopedApiCall call;
  return Engine::Get().WindowFocusPage(window);
}
jaal_status ApiWindowSetState(jaal_handle window, jaal_window_state state) {
  ScopedApiCall call;
  return Engine::Get().WindowSetState(window, state);
}
jaal_status ApiWindowCreateWith(const jaal_window_options* options,
                                jaal_handle* out_window) {
  ScopedApiCall call;
  return Engine::Get().WindowCreateWith(options, out_window);
}
jaal_status ApiWindowSetStyle(jaal_handle window,
                              const jaal_window_style* style) {
  ScopedApiCall call;
  return Engine::Get().WindowSetStyle(window, style);
}
jaal_status ApiWindowBeginDrag(jaal_handle window) {
  ScopedApiCall call;
  return Engine::Get().WindowBeginDrag(window);
}
jaal_status ApiTabNavigate(jaal_handle tab, jaal_nav_action action) {
  ScopedApiCall call;
  return Engine::Get().TabNavigate(tab, action);
}
jaal_status ApiImageCopy(uint32_t id,
                         int32_t* out_width,
                         int32_t* out_height,
                         uint8_t* pixels,
                         uint32_t pixels_size) {
  ScopedApiCall call;
  return Engine::Get().ImageCopy(id, out_width, out_height, pixels,
                                 pixels_size);
}
jaal_status ApiExtensionsList(jaal_handle tab,
                              char* json,
                              uint32_t json_size,
                              uint32_t* out_size) {
  ScopedApiCall call;
  return Engine::Get().ExtensionsList(tab, json, json_size, out_size);
}
jaal_status ApiExtensionSetPinned(jaal_handle window,
                                  const char* extension_id,
                                  uint8_t pinned) {
  ScopedApiCall call;
  return Engine::Get().ExtensionSetPinned(window, extension_id, pinned);
}
jaal_status ApiExtensionRunAction(jaal_handle tab,
                                  const char* extension_id,
                                  jaal_rect anchor) {
  ScopedApiCall call;
  return Engine::Get().ExtensionRunAction(tab, extension_id, anchor);
}
jaal_status ApiTabRestoreClosed(jaal_handle window) {
  ScopedApiCall call;
  return Engine::Get().TabRestoreClosed(window);
}
jaal_status ApiWindowRestoreSession(jaal_handle window) {
  ScopedApiCall call;
  return Engine::Get().WindowRestoreSession(window);
}
jaal_status ApiTabMove(jaal_handle tab, int32_t index) {
  ScopedApiCall call;
  return Engine::Get().TabMove(tab, index);
}
jaal_status ApiTabFind(jaal_handle tab,
                       const char* text,
                       uint8_t forward,
                       uint8_t match_case) {
  ScopedApiCall call;
  return Engine::Get().TabFind(tab, text, forward != 0, match_case != 0);
}
jaal_status ApiTabFindStop(jaal_handle tab) {
  ScopedApiCall call;
  return Engine::Get().TabFindStop(tab);
}
jaal_status ApiWindowSetPromptAnchor(jaal_handle window, jaal_rect anchor) {
  ScopedApiCall call;
  return Engine::Get().WindowSetPromptAnchor(window, anchor);
}
jaal_status ApiDownloadsList(jaal_handle window,
                             char* json,
                             uint32_t json_size,
                             uint32_t* out_size) {
  ScopedApiCall call;
  return Engine::Get().DownloadsList(window, json, json_size, out_size);
}
jaal_status ApiDownloadAct(jaal_handle window,
                           uint32_t id,
                           jaal_download_action action) {
  ScopedApiCall call;
  return Engine::Get().DownloadAct(window, id, action);
}
jaal_status ApiWindowProfileDir(jaal_handle window,
                                char* path,
                                uint32_t path_size,
                                uint32_t* out_size) {
  ScopedApiCall call;
  return Engine::Get().WindowProfileDir(window, path, path_size, out_size);
}

jaal_status ApiTabMedia(jaal_handle tab, jaal_media_action action) {
  ScopedApiCall call;
  return Engine::Get().TabMedia(tab, action);
}

jaal_status ApiWindowSetPaint(jaal_handle window,
                              const jaal_window_paint* paint) {
  ScopedApiCall call;
  return Engine::Get().WindowSetPaint(window, paint);
}

jaal_status ApiTabCommand(jaal_handle tab, jaal_tab_command command) {
  ScopedApiCall call;
  return Engine::Get().TabCommand(tab, command);
}

jaal_status ApiWindowConfirmClose(jaal_handle window, uint8_t close) {
  ScopedApiCall call;
  return Engine::Get().WindowConfirmClose(window, close);
}

jaal_status ApiSuggestStart(jaal_handle window,
                            const char* text,
                            uint32_t cursor,
                            uint8_t prevent_inline) {
  ScopedApiCall call;
  return Engine::Get().SuggestStart(window, text, cursor, prevent_inline);
}

jaal_status ApiSuggestStop(jaal_handle window) {
  ScopedApiCall call;
  return Engine::Get().SuggestStop(window);
}

jaal_status ApiSuggestionsList(jaal_handle window,
                               char* json,
                               uint32_t json_size,
                               uint32_t* out_size) {
  ScopedApiCall call;
  return Engine::Get().SuggestionsList(window, json, json_size, out_size);
}

jaal_status ApiRefreshComposer(jaal_handle window) {
  ScopedApiCall call;
  return Engine::Get().RefreshComposer(window);
}

jaal_status ApiImportScan() {
  ScopedApiCall call;
  return Engine::Get().ImportScan();
}

jaal_status ApiImportSources(char* json, uint32_t json_size, uint32_t* out_size) {
  ScopedApiCall call;
  return Engine::Get().ImportSources(json, json_size, out_size);
}

jaal_status ApiImportStart(jaal_handle window, const char* request) {
  ScopedApiCall call;
  return Engine::Get().ImportStart(window, request);
}

jaal_status ApiImportPasswordsCsv(jaal_handle window, const char* path) {
  ScopedApiCall call;
  return Engine::Get().ImportPasswordsCsv(window, path);
}

jaal_status ApiImportStatus(char* json, uint32_t json_size, uint32_t* out_size) {
  ScopedApiCall call;
  return Engine::Get().ImportStatus(json, json_size, out_size);
}

jaal_status ApiSetDefaultSearch(jaal_handle window, const char* engine_id) {
  ScopedApiCall call;
  return Engine::Get().SetDefaultSearch(window, engine_id);
}

jaal_status ApiGetPref(jaal_handle window, const char* name, char* json,
                      uint32_t json_size, uint32_t* out_size) {
  ScopedApiCall call;
  return Engine::Get().GetPref(window, name, json, json_size, out_size);
}

jaal_status ApiSetPref(jaal_handle window, const char* name, const char* json) {
  ScopedApiCall call;
  return Engine::Get().SetPref(window, name, json);
}

jaal_status ApiGetSiteAutoplay(jaal_handle window, const char* url,
                               uint8_t* out_allowed) {
  ScopedApiCall call;
  return Engine::Get().GetSiteAutoplay(window, url, out_allowed);
}

jaal_status ApiSetSiteAutoplay(jaal_handle window, const char* url,
                               uint8_t allowed) {
  ScopedApiCall call;
  return Engine::Get().SetSiteAutoplay(window, url, allowed);
}

jaal_status ApiTabOpenTyped(jaal_handle window, const char* url,
                           uint8_t foreground, jaal_handle* out_tab) {
  ScopedApiCall call;
  return Engine::Get().TabOpen(window, url, foreground, out_tab, /*typed=*/true);
}

jaal_status ApiSearchUrl(jaal_handle window, const char* query, char* json,
                         uint32_t json_size, uint32_t* out_size) {
  ScopedApiCall call;
  return Engine::Get().SearchUrl(window, query, json, json_size, out_size);
}

jaal_status ApiTabOpenRestored(jaal_handle window,
                               const char* url,
                               const char* title,
                               jaal_handle* out_tab) {
  ScopedApiCall call;
  return Engine::Get().TabOpenRestored(window, url, title, out_tab);
}

jaal_status ApiTabFaviconCopy(jaal_handle tab,
                              uint32_t id,
                              uint8_t* png,
                              uint32_t png_size,
                              uint32_t* out_size) {
  ScopedApiCall call;
  return Engine::Get().TabFaviconCopy(tab, id, png, png_size, out_size);
}

jaal_status ApiRequestPageFavicon(jaal_handle window, const char* url) {
  ScopedApiCall call;
  return Engine::Get().RequestPageFavicon(window, url);
}

jaal_status ApiBrowserLeaseStart(jaal_handle tab, uint64_t* out_epoch) {
  ScopedApiCall call;
  return Engine::Get().BrowserLeaseStart(tab, out_epoch);
}

jaal_status ApiBrowserLeaseStartGuarded(jaal_handle tab, uint64_t* out_epoch) {
  ScopedApiCall call;
  return Engine::Get().BrowserLeaseStart(tab, out_epoch, true);
}

jaal_status ApiBrowserApprovalResolve(jaal_handle tab, uint64_t epoch,
                                      const char* request_id, uint8_t approve) {
  ScopedApiCall call;
  return Engine::Get().BrowserApprovalResolve(tab, epoch, request_id, approve != 0);
}

jaal_status ApiBrowserOpenLeased(jaal_handle window, const char* url,
                                jaal_handle* out_tab, uint64_t* out_epoch) {
  ScopedApiCall call;
  return Engine::Get().BrowserOpenLeased(window, url, out_tab, out_epoch);
}

jaal_status ApiBrowserLeaseEnd(jaal_handle tab, uint64_t epoch) {
  ScopedApiCall call;
  return Engine::Get().BrowserLeaseEnd(tab, epoch);
}

jaal_status ApiBrowserLeasePause(jaal_handle tab, uint64_t epoch) {
  ScopedApiCall call;
  return Engine::Get().BrowserLeasePause(tab, epoch);
}

jaal_status ApiBrowserSnapshot(jaal_handle tab, uint64_t epoch,
                                jaal_browser_reply reply, void* user_data) {
  ScopedApiCall call;
  return Engine::Get().BrowserSnapshot(tab, epoch, reply, user_data);
}

jaal_status ApiBrowserScreenshot(jaal_handle tab, uint64_t epoch,
                                jaal_browser_reply reply, void* user_data) {
  ScopedApiCall call;
  return Engine::Get().BrowserScreenshot(tab, epoch, reply, user_data);
}

jaal_status ApiBrowserAct(jaal_handle tab, uint64_t epoch, const char* request,
                           jaal_browser_reply reply, void* user_data) {
  ScopedApiCall call;
  return Engine::Get().BrowserAct(tab, epoch, request, reply, user_data);
}

constexpr jaal_engine_api kApi = {
    .struct_size = sizeof(jaal_engine_api),
    .abi_major = JAAL_ENGINE_ABI_MAJOR,
    .abi_minor = JAAL_ENGINE_ABI_MINOR,
    .set_event_sink = &ApiSetEventSink,
    .quit = &ApiQuit,
    .window_create = &ApiWindowCreate,
    .window_close = &ApiWindowClose,
    .window_native_handle = &ApiWindowNativeHandle,
    .window_set_page_rect = &ApiWindowSetPageRect,
    .tab_open = &ApiTabOpen,
    .tab_close = &ApiTabClose,
    .tab_activate = &ApiTabActivate,
    .tab_load = &ApiTabLoad,
    .set_shortcut_filter = &ApiSetShortcutFilter,
    .window_set_page_placement = &ApiWindowSetPagePlacement,
    .window_attach_view = &ApiWindowAttachView,
    .window_update_view = &ApiWindowUpdateView,
    .window_detach_view = &ApiWindowDetachView,
    .window_focus_page = &ApiWindowFocusPage,
    .window_set_state = &ApiWindowSetState,
    .window_create_with = &ApiWindowCreateWith,
    .window_set_style = &ApiWindowSetStyle,
    .window_begin_drag = &ApiWindowBeginDrag,
    .tab_navigate = &ApiTabNavigate,
    .image_copy = &ApiImageCopy,
    .extensions_list = &ApiExtensionsList,
    .extension_set_pinned = &ApiExtensionSetPinned,
    .extension_run_action = &ApiExtensionRunAction,
    .tab_restore_closed = &ApiTabRestoreClosed,
    .window_restore_session = &ApiWindowRestoreSession,
    .tab_move = &ApiTabMove,
    .window_profile_dir = &ApiWindowProfileDir,
    .tab_find = &ApiTabFind,
    .tab_find_stop = &ApiTabFindStop,
    .window_set_prompt_anchor = &ApiWindowSetPromptAnchor,
    .downloads_list = &ApiDownloadsList,
    .download_act = &ApiDownloadAct,
    .window_set_paint = &ApiWindowSetPaint,
    .tab_media = &ApiTabMedia,
    .tab_command = &ApiTabCommand,
    .window_confirm_close = &ApiWindowConfirmClose,
    .suggest_start = &ApiSuggestStart,
    .suggest_stop = &ApiSuggestStop,
    .suggestions_list = &ApiSuggestionsList,
    .import_scan = &ApiImportScan,
    .import_sources = &ApiImportSources,
    .import_start = &ApiImportStart,
    .import_passwords_csv = &ApiImportPasswordsCsv,
    .import_status = &ApiImportStatus,
    .set_default_search = &ApiSetDefaultSearch,
    .tab_open_typed = &ApiTabOpenTyped,
    .search_url = &ApiSearchUrl,
    .tab_open_restored = &ApiTabOpenRestored,
    .window_attach_overlay = &ApiWindowAttachOverlay,
    .window_set_overlay_blurs = &ApiWindowSetOverlayBlurs,
    .window_attach_overlay_popup = &ApiWindowAttachOverlayPopup,
    .browser_lease_start = &ApiBrowserLeaseStart,
    .browser_lease_end = &ApiBrowserLeaseEnd,
    .browser_snapshot = &ApiBrowserSnapshot,
    .browser_act = &ApiBrowserAct,
    .tab_favicon_copy = &ApiTabFaviconCopy,
    .request_page_favicon = &ApiRequestPageFavicon,
    .get_pref = &ApiGetPref,
    .set_pref = &ApiSetPref,
    .window_refresh_composer = &ApiRefreshComposer,
    .get_site_autoplay = &ApiGetSiteAutoplay,
    .set_site_autoplay = &ApiSetSiteAutoplay,
    .browser_screenshot = &ApiBrowserScreenshot,
    .browser_lease_start_guarded = &ApiBrowserLeaseStartGuarded,
    .browser_approval_resolve = &ApiBrowserApprovalResolve,
    .browser_open_leased = &ApiBrowserOpenLeased,
    .browser_lease_pause = &ApiBrowserLeasePause,
};

// The size of the first table version (1.0), which ends before the first
// call 1.1 added. A UI library built against a later minor version passes a
// bigger size and checks struct_size before using newer calls; one built
// against an older version must pass at least this.
constexpr uint32_t kFirstApiSize =
    offsetof(jaal_engine_api, set_shortcut_filter);

}  // namespace

// static
const jaal_engine_api* Engine::GetApi(uint32_t abi_major,
                                      uint32_t struct_size) {
  if (abi_major != JAAL_ENGINE_ABI_MAJOR || struct_size < kFirstApiSize) {
    LOG(ERROR) << "jaal: the UI library asked for ABI " << abi_major
               << " with a table of " << struct_size << " bytes; the engine is "
               << JAAL_ENGINE_ABI_MAJOR << " with " << kFirstApiSize;
    return nullptr;
  }
  return &kApi;
}

}  // namespace jaal
