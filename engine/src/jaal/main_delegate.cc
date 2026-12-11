#include "jaal/main_delegate.h"

#include <memory>
#include <string>

#include "base/base_paths.h"
#include "base/base_switches.h"
#include "base/command_line.h"
#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/logging.h"
#include "base/native_library.h"
#include "base/path_service.h"
#include "base/task/single_thread_task_runner.h"
#include "build/build_config.h"
#include "chrome/browser/chrome_browser_main.h"
#include "chrome/browser/chrome_browser_main_extra_parts.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface_iterator.h"
#include "chrome/browser/ui/browser_window/public/desktop_browser_window_capabilities.h"
#include "chrome/browser/ui/browser_window_deleter.h"
#include "chrome/common/chrome_switches.h"
#include "content/public/common/content_switches.h"
#include "jaal/browser_approval_navigation.h"
#include "jaal/adblock.h"
#include "jaal/agent_files.h"
#include "jaal/browser_window.h"
#include "jaal/download_hold.h"
#include "jaal/engine.h"
#include "jaal/hooks.h"
#include "jaal/public/jaal_engine.h"
#include "net/base/filename_util.h"
#include "url/gurl.h"
#include "url/url_constants.h"

#if BUILDFLAG(IS_WIN)
#include "ui/views/win/hwnd_util.h"
#endif

#if BUILDFLAG(IS_MAC)
#include "base/apple/bundle_locations.h"
#endif

namespace jaal {

#if BUILDFLAG(IS_WIN)
void JaalBrowserWindow::OnPageInputWindowPlaced(aura::Window* page) {
  views::Widget* widget = views::Widget::GetTopLevelWidgetForNativeView(page);
  if (!widget) {
    return;
  }
  auto* window = static_cast<JaalBrowserWindow*>(
      widget->GetNativeWindowProperty(kJaalBrowserWindowKey));
  if (window) {
    window->RaiseAttachedViewsLater();
  }
}
#endif

namespace {

#if BUILDFLAG(IS_WIN)
constexpr base::FilePath::CharType kUiLibraryName[] =
    FILE_PATH_LITERAL("jaal_ui.dll");
#elif BUILDFLAG(IS_MAC)
constexpr base::FilePath::CharType kUiLibraryName[] =
    FILE_PATH_LITERAL("libjaal_ui.dylib");
#endif

// Loaded once in the browser process and never unloaded: GPUI keeps code and
// statics in it for the life of the process.
base::NativeLibrary g_ui_library = nullptr;
jaal_ui_main_fn g_ui_main = nullptr;

std::unique_ptr<BrowserWindow, BrowserWindowDeleter> CreateJaalBrowserWindow(
    BrowserWindowInterface* browser,
    bool user_gesture,
    bool in_tab_dragging) {
  // Normal windows are the app's. Popups, app windows, DevTools and PiP keep
  // Chrome's own window until M4 decides each of them.
  if (browser->GetType() != BrowserWindowInterface::Type::TYPE_NORMAL) {
    return nullptr;
  }
  auto window = std::unique_ptr<BrowserWindow, BrowserWindowDeleter>(
      new JaalBrowserWindow(browser));
#if BUILDFLAG(IS_WIN)
  if (g_jaal_set_taskbar_identity) {
    g_jaal_set_taskbar_identity(
        views::HWNDForNativeWindow(window->GetNativeWindow()));
  }
#endif
  return window;
}

// Whether a closing window joins the closed tabs that Ctrl+Shift+T reopens.
// The app restores the last session at every start, so the windows a quit
// closes, and a profile's last window, come back that way; listing them as
// closed too would reopen their tabs a second time.
bool ShouldRecordClosedWindow(BrowserWindowInterface* closing) {
  if (browser_shutdown::IsTryingToQuit()) {
    return false;
  }
  bool another_window = false;
  ForEachCurrentBrowserWindowInterfaceOrderedByActivation(
      [&](BrowserWindowInterface* other) {
        // As Chrome counts last windows: one that is closing already doesn't
        // count.
        if (other != closing &&
            other->GetType() == BrowserWindowInterface::Type::TYPE_NORMAL &&
            other->GetProfile() == closing->GetProfile() &&
            !other->capabilities()->IsAttemptingToCloseBrowser()) {
          another_window = true;
        }
        return !another_window;
      });
  return another_window;
}

// Runs the app's UI once the browser has started.
class JaalBrowserMainParts : public ChromeBrowserMainExtraParts {
 public:
  JaalBrowserMainParts() = default;
  JaalBrowserMainParts(const JaalBrowserMainParts&) = delete;
  JaalBrowserMainParts& operator=(const JaalBrowserMainParts&) = delete;
  ~JaalBrowserMainParts() override = default;

  // ChromeBrowserMainExtraParts:
  void PreBrowserStart() override { Engine::Get().OnBrowserStarting(); }

  void PostBrowserStart() override {
    // Posted, so the UI starts from the top of the loop like everything else
    // the engine sends it.
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce([] { Engine::Get().StartUi(g_ui_main); }));
  }

  void PostMainMessageLoopRun() override { Engine::Get().OnMainLoopEnded(); }
};

void AddBrowserMainParts(ChromeBrowserMainParts* parts) {
  parts->AddParts(std::make_unique<JaalBrowserMainParts>());
}

#if BUILDFLAG(IS_WIN)
bool ProcessShellLaunch(const base::CommandLine& command_line) {
  const auto& argv = command_line.argv();
  if (argv.size() < 3 || argv[argv.size() - 2] != FILE_PATH_LITERAL("--")) {
    return false;
  }
  const auto args = command_line.GetArgs();
  if (args.size() != 1) {
    return false;
  }
  const base::FilePath path(args.front());
  const GURL target = path.IsAbsolute() ? net::FilePathToFileURL(path)
                                       : GURL(path.AsUTF8Unsafe());
  if (!target.is_valid() ||
      !(target.SchemeIsHTTPOrHTTPS() || target.SchemeIs(url::kFileScheme))) {
    return false;
  }
  Engine::Get().OpenShellUrl(target.spec());
  return true;
}
#endif

}  // namespace

JaalMainDelegate::JaalMainDelegate(const StartupTimestamps& timestamps)
    : ChromeMainDelegate(timestamps) {}

JaalMainDelegate::~JaalMainDelegate() = default;

std::optional<int> JaalMainDelegate::BasicStartupComplete() {
  base::CommandLine* command_line = base::CommandLine::ForCurrentProcess();
  const bool is_browser =
      command_line->GetSwitchValueASCII(switches::kProcessType).empty();
  if (is_browser) {
    // The app opens windows itself, and jaal shows none of Chrome's first-run
    // or default-browser UI.
    command_line->AppendSwitch(switches::kNoFirstRun);
    command_line->AppendSwitch(switches::kNoDefaultBrowserCheck);
    command_line->AppendSwitch(switches::kNoStartupWindow);
    // Chromium deletes visits older than 90 days and refuses to add older
    // ones, so history imported from Arc or Zen would lose its old pages.
    // The switch comes from ungoogled-chromium's
    // add-flag-to-disable-local-history-expiration.patch.
    command_line->AppendSwitch("keep-old-history");

    g_jaal_webui_browser_enabled = true;
    g_jaal_create_browser_window = &CreateJaalBrowserWindow;
    g_jaal_add_browser_main_parts = &AddBrowserMainParts;
#if BUILDFLAG(IS_WIN)
    g_jaal_process_shell_launch = &ProcessShellLaunch;
    g_jaal_page_input_window_placed = &JaalBrowserWindow::OnPageInputWindowPlaced;
#endif
    g_jaal_skip_extension_post_install_dialog = true;
    g_jaal_should_record_closed_window = &ShouldRecordClosedWindow;
    g_jaal_navigation_throttle = &RegisterBrowserApprovalNavigation;
    content::g_jaal_hold_download = &HoldAgentDownload;
    g_jaal_run_file_chooser = &RunAgentFileChooser;
    g_jaal_refuse_file_picker = &RefuseAgentFilePicker;
    g_jaal_autoplay_flags = &AutoplayFlagsForNavigation;
    g_jaal_add_component_extensions = &AddBundledExtension;
  }
  return ChromeMainDelegate::BasicStartupComplete();
}

std::optional<int> JaalMainDelegate::PreBrowserMain() {
  std::optional<int> exit_code = ChromeMainDelegate::PreBrowserMain();
  if (exit_code.has_value()) {
    return exit_code;
  }

  // Before any profile opens, so a wrong UI library never touches user data.
#if BUILDFLAG(IS_MAC)
  const base::FilePath dir = base::apple::OuterBundlePath()
                                 .AppendASCII("Contents")
                                 .AppendASCII("Frameworks");
#else
  base::FilePath dir;
  CHECK(base::PathService::Get(base::DIR_MODULE, &dir));
#endif
  const base::FilePath path = dir.Append(kUiLibraryName);
  base::NativeLibraryLoadError error;
  g_ui_library = base::LoadNativeLibrary(path, &error);
  if (!g_ui_library) {
    LOG(ERROR) << "jaal: can't load the UI library " << path << ": "
               << error.ToString();
    return kExitUiLibraryMissing;
  }
  auto abi_major = reinterpret_cast<jaal_ui_abi_major_fn>(
      base::GetFunctionPointerFromNativeLibrary(g_ui_library,
                                                "jaal_ui_abi_major"));
  g_ui_main = reinterpret_cast<jaal_ui_main_fn>(
      base::GetFunctionPointerFromNativeLibrary(g_ui_library, "jaal_ui_main"));
  if (!abi_major || !g_ui_main) {
    LOG(ERROR) << "jaal: " << path
               << " doesn't export jaal_ui_abi_major and jaal_ui_main";
    return kExitUiLibraryAbiMismatch;
  }
  if (abi_major() != JAAL_ENGINE_ABI_MAJOR) {
    LOG(ERROR) << "jaal: " << path << " is built for engine ABI "
               << abi_major() << "; this engine is " << JAAL_ENGINE_ABI_MAJOR;
    return kExitUiLibraryAbiMismatch;
  }
#if BUILDFLAG(IS_WIN)
  // Older UI DLLs still use the first-window path in the UI.
  g_jaal_set_taskbar_identity = reinterpret_cast<JaalSetTaskbarIdentityHook>(
      base::GetFunctionPointerFromNativeLibrary(
          g_ui_library, "jaal_ui_set_taskbar_identity"));
#endif
  return std::nullopt;
}

}  // namespace jaal
