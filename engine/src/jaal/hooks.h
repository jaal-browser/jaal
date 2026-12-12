// Hooks in Chrome's own files. Each is defined in the Chrome file that reads
// it, and a null hook (or false) means stock Chrome. Chrome's file and our
// layer both include this header, so a changed signature fails to compile
// instead of crashing at the first call.
//
// Only forward declarations here: Chrome's files include this with
// `// nogncheck`, and it must not pull //jaal's dependencies into theirs.

#ifndef JAAL_HOOKS_H_
#define JAAL_HOOKS_H_

#include <stdint.h>

#include <memory>

namespace base {
class CommandLine;
}

template <class T>
class scoped_refptr;

namespace blink::mojom {
class FileChooserParams;
}

namespace content {
class FileSelectListener;
class NavigationThrottleRegistry;
class RenderFrameHost;
}

class BrowserWindow;
class BrowserWindowInterface;
class ChromeBrowserMainParts;
class GURL;
class Profile;
struct BrowserWindowDeleter;

// chrome/browser/ui/webui_browser/webui_browser.cc: when true,
// IsWebUIBrowserEnabled() answers true in this process while the kWebium
// feature stays off. We get Chrome's guards for a browser without a
// BrowserView, without Webium's renderer add-on in every page.
extern bool g_jaal_webui_browser_enabled;

// chrome/browser/ui/views/frame/browser_window_factory.cc: asked first for
// every new browser window. Returning null falls back to Chrome's own window.
using JaalCreateBrowserWindowHook =
    std::unique_ptr<BrowserWindow, BrowserWindowDeleter> (*)(
        BrowserWindowInterface* browser,
        bool user_gesture,
        bool in_tab_dragging);
extern JaalCreateBrowserWindowHook g_jaal_create_browser_window;

// chrome/browser/chrome_browser_main.cc: lets jaal add its own startup parts
// to the browser process.
using JaalAddBrowserMainPartsHook = void (*)(ChromeBrowserMainParts* parts);
extern JaalAddBrowserMainPartsHook g_jaal_add_browser_main_parts;

// Lets jaal receive Windows shell launches in the process that owns the UI.
// False leaves the command line with Chromium's startup handler.
using JaalProcessShellLaunchHook = bool (*)(const base::CommandLine&);
extern JaalProcessShellLaunchHook g_jaal_process_shell_launch;

// Windows: gives Chromium-owned browser windows the installed app's identity.
// The argument is the HWND. False leaves Chromium's own properties in place.
using JaalSetTaskbarIdentityHook = bool (*)(void*);
extern JaalSetTaskbarIdentityHook g_jaal_set_taskbar_identity;

// chrome/browser/ui/extensions/extension_install_ui_desktop.cc: when true,
// Chrome shows nothing after an extension installs. Its "has been added"
// dialog anchors to the toolbar's extensions button. jaal has no toolbar, so
// Chrome falls back to a window-modal dialog with no buttons on Windows, which
// leaves the window disabled until the user finds Esc. Closing it then runs a
// callback that reads BrowserView's toolbar, which jaal's window doesn't have.
// jaal's UI lists installed extensions itself.
extern bool g_jaal_skip_extension_post_install_dialog;

// chrome/browser/ui/unload_controller.cc and browser_tab_strip_model_delegate.cc:
// asked before a closing window, and then each of its tabs, join the closed
// tabs that Ctrl+Shift+T reopens; false leaves them out. jaal leaves out a
// profile's last window and every window a quit closes: the session brings
// their tabs back at the next start, so reopening them too would show every
// tab twice.
using JaalShouldRecordClosedWindowHook =
    bool (*)(BrowserWindowInterface* browser);
extern JaalShouldRecordClosedWindowHook g_jaal_should_record_closed_window;

// chrome/browser/chrome_content_browser_client.cc.
using JaalNavigationThrottleHook = void (*)(content::NavigationThrottleRegistry&);
extern JaalNavigationThrottleHook g_jaal_navigation_throttle;

// content/browser/web_contents/web_contents_impl.cc: asked before a page's
// file dialog opens, ahead of the rule that background tabs get none. True
// takes `listener`, which must hear one answer, and no dialog opens.
using JaalRunFileChooserHook =
    bool (*)(content::RenderFrameHost*,
             scoped_refptr<content::FileSelectListener>& listener,
             const blink::mojom::FileChooserParams&);
extern JaalRunFileChooserHook g_jaal_run_file_chooser;

// chrome/browser/file_system_access/chrome_file_system_access_permission_context.cc:
// asked before a File System Access picker opens. True refuses it.
using JaalRefuseFilePickerHook = bool (*)(content::RenderFrameHost*);
extern JaalRefuseFilePickerHook g_jaal_refuse_file_picker;

// Asked before a frame commits, with the top-level URL. Zero leaves Chrome's
// autoplay rules in effect.
using JaalAutoplayFlagsHook = int32_t (*)(Profile*, const GURL&);
extern JaalAutoplayFlagsHook g_jaal_autoplay_flags;

// chrome/browser/extensions/chrome_extension_system.cc: called after Chrome
// registers its own component extensions for a regular profile. jaal adds the
// built-in uBlock Origin there.
extern void (*g_jaal_add_component_extensions)(Profile* profile);

namespace aura {
class Window;
}

// Called after Chromium places its native Windows input child over an Aura page.
using JaalPageInputWindowPlacedHook = void (*)(aura::Window* page);
extern JaalPageInputWindowPlacedHook g_jaal_page_input_window_placed;

#endif  // JAAL_HOOKS_H_
