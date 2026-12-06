# Engine plan

The engine is Chromium plus jaal's patches. On Windows it loads the GPUI UI library in the browser process. The milestones below track the Windows work and the Mac port.

It merges two plans written separately on 2026-11-09 from the same brief, one by Claude Fable and one by GPT Astra: [Fable's](research/2026-11-09-engine-plan-fable.md) and [Astra's](research/2026-11-09-engine-plan-astra.md). Those two files carry the file and line citations behind each choice. Where the two plans disagreed, the last section says what we picked and why. Chromium paths below are from 156.0.8078.88.

## Summary

- Our code is a layer inside Chromium's `chrome/` browser layer, the way Ardia does it. Our window class reuses the code of Chrome's own toolbar-less window, `WebUIBrowserWindow` (`chrome/browser/ui/webui_browser/`). We leave its `kWebium` feature flag off (`chrome/common/chrome_features.cc:1941`) and hook the one check Chrome's code asks instead (see below).
- Chrome's code keeps doing everything a browser does: extensions and the Web Store, passwords, autofill, downloads, permissions, DevTools, PDF, print. We replace the window UI and nothing else.
- Each top-level window is a Chrome `views::Widget`. GPUI draws the sidebar inside it, each page is a `views::WebView` next to it, and the command bar and other overlays stay see-through child windows (fix A).
- The app talks to the engine through one C header, `jaal_engine.h`, wrapped by two Rust crates. Every call runs on Chromium's UI thread, which is the main thread. GPUI runs on that thread inside Chromium's loop.
- The executable is Chrome's own launcher, renamed. The Rust UI is a library (`jaal_ui.dll`, `libjaal_ui.dylib`) that the engine loads in the browser process.
- Every milestone passes on Windows first, on the Windows laptop. The Mac is one port milestone after them. Its builds will run on Depot, because Chromium can't build a Mac version on Windows.
- How often we rebase onto new Chrome versions is decided when jaal is first published.

## Why a layer inside `chrome/`

| Way | Full extensions and Web Store | Upkeep | Verdict |
|---|---|---|---|
| Layer inside `chrome/`, starting from `WebUIBrowserWindow` | Yes, it is Chrome's own extension code | Our hooks and our folder. Google maintains the toolbar-less window and the guards around it | **Pick** |
| Layer inside `chrome/`, our own window from scratch (Ardia) | Yes | Ardia carries about 40 hooked files and 77 patches, many for spots Webium already guards | Fallback if Webium changes shape |
| CEF in Chrome style, plus our patches | CEF says Chrome style has full Chrome features. Our window layout was unproven in Chrome style | Three layers to rebase each release: Chromium, CEF's own patches to Chrome, ours | Retired with the UI bake-off |
| Content-layer embedder (Electron) | No. Electron loads unpacked extensions and supports a subset of the APIs | We would rebuild passwords, autofill, permissions, PDF and the rest | No |
| WebView2 | Edge extensions only, and Windows only | Not ours to change | No |

Webium matters because `BrowserWindow` has 74 pure virtual methods and Chrome's own `BrowserView` is 6,191 lines. `WebUIBrowserWindow` already implements that interface with a widget, a web view, a tab-modal dialog host, an exclusive-access context (fullscreen and pointer lock) and a stub location bar. Fifteen files in `chrome/` already skip `BrowserView` work when Webium is on. Ardia had to write a hook for each of these spots by hand.

We don't turn the flag on, because it also adds `WebUIBrowserRendererExtension` to every frame of every page (`chrome/renderer/chrome_content_renderer_client.cc:848`). That is code in every renderer we don't need, and it is the only place that reads the flag itself.

The browser-side guards all ask one function, `webui_browser::IsWebUIBrowserEnabled()` (`chrome/browser/ui/webui_browser/webui_browser.cc:17`). One hook makes it return true in jaal's browser process while the flag stays off, so we get the guards without the renderer add-on.

Webium is an experiment, so Google can move or reshape it. Our window is our own class in our own folder, and it copies or reuses Webium's helper classes (modal dialog host, exclusive-access context, find-bar owner). A move costs us include paths.

### Webium audit (M2)

Every caller of `IsWebUIBrowserEnabled()` in 156.0.8078.88, and what it does in jaal now that the answer is true:

| Caller | With the answer true | Do we want it? |
|---|---|---|
| `chrome/browser/ui/views/frame/browser_window_factory.cc:45` | Makes a `WebUIBrowserWindow` for a normal window | Never reached for normal windows: our hook answers first, four lines up |
| `chrome/browser/ui/browser_window/internal/browser_window_features.cc:352` | Gives a normal window Webium's element tracker (`BrowserElementsWebUiBrowser`) instead of the Views one | Yes. The Views one needs a `BrowserView`. Our window hands it its widget |
| `chrome/browser/ui/tabs/tab_features.cc:646` | No `SadTabHelper`: a crashed tab shows nothing from Chrome | Yes, by plan: the app draws its own crash page. **Open** until the `tab_crashed` event exists (M4); until then a crashed tab is blank |
| `chrome/browser/ui/views/side_panel/side_panel_helper.cc:38` | Registers only the reading list and bookmarks side panels | Neutral. jaal has no Chrome side panel; extension side panels come in M5 |
| `chrome/browser/ui/toasts/toast_controller.cc:326` | With no anchor view, a toast is dropped instead of hitting a test-only CHECK | Yes. Toasts are the app's to draw (M6) |
| `chrome/browser/ui/read_anything/read_anything_side_panel_controller.cc:246` | With no side panel UI, returns instead of hitting a test-only CHECK | Yes |
| `chrome/browser/ui/browser_tabrestore.cc:125` | Skips two debug checks on the contents size of a restored tab | Yes. They assume `BrowserView`'s layout |
| `chrome/browser/ui/webui/new_tab_page/new_tab_page_handler.cc:871` and `:1200`, `chrome/browser/ui/webui/side_panel/customize_chrome/customize_chrome_page_handler.cc:550` | Skip the new tab page's footer, whose controller needs a `BrowserView` | Yes |
| `chrome/browser/ui/webui/side_panel/reading_list/reading_list_ui.cc:70` | Tells the reading list page it is in a WebUI browser | Neutral. Nothing shows that page yet |
| `chrome/browser/chrome_browser_interface_binders_webui_parts_desktop.cc:635` | Registers Mojo interfaces for Webium's own page, `chrome://webui-browser` | Harmless: the page can't load (next row) |
| `chrome/browser/ui/webui_browser/webui_browser_ui.cc:92` | Made `chrome://webui-browser` loadable. Opening it in a jaal tab crashed the browser, because the page expects Webium's own window | **No. Fixed** by `webui-browser-page-flag-only.patch`: this one check reads the flag itself. The acceptance run opens the page as a tab |
| `chrome/browser/ui/webui_browser/webui_browser.cc:26` (`IsBrowserUIWebContents`) | Asks whether a page is Webium's UI page | Answers false for every jaal page, because none belongs to a `WebUIBrowserWindow` |
| `chrome/browser/sessions/session_restore.cc:859` | Text of a ChromeOS-only CHECK message | Not built on Windows or the Mac |

## Process and startup

| | Mac | Windows |
|---|---|---|
| Executable | `jaal.app/Contents/MacOS/jaal`, Chrome's stub that loads the framework and calls `ChromeMain` | `jaal.exe`, Chrome's stub. It sets up crash reporting, `chrome_elf` and the sandbox before loading the main DLL. Child processes run the same exe |
| Engine library | `jaal Engine.framework`, with Chrome's helper apps inside | `jaal_engine.dll` and `jaal_elf.dll` |
| UI library | `libjaal_ui.dylib` | `jaal_ui.dll` |

The UI is a library because on Windows the executable has to be Chrome's: it does the sandbox and `chrome_elf` setup before anything else (`chrome/app/chrome_exe_main_win.cc`, `main_dll_loader_win.cc`). The Mac uses the same layout so there is one model. UI work still never needs a Chromium build: `cargo build` writes the library, and a script copies it into a downloaded engine.

Startup:

1. The exe calls `ChromeMain`, which creates our `JaalMainDelegate`, a subclass of Chrome's `ChromeMainDelegate`. It sets the `IsWebUIBrowserEnabled()` hook and passes `--no-first-run`, `--no-default-browser-check` and `--no-startup-window`.
2. The browser process loads profiles and takes a keep-alive, so it outlives its last window.
3. After `PostBrowserStart`, the engine loads the UI library from a fixed path inside the bundle, checks its ABI version, and posts a task that calls `jaal_ui_main(api)`. Helper processes never load it.
4. `jaal_ui_main` starts GPUI in embedded mode, asks the engine for a window, and opens tabs.

GPUI needs an embedded mode in our fork (`third_party/gpui`, recorded in `JAAL.md`):

- On both OSes, setup is split from the loop. GPUI's Windows `run()` also starts its vsync thread before `GetMessageW` (`third_party/gpui/src/platform/windows/platform.rs:308`), so embedded start has to do that setup without entering the loop.
- On the Mac, Chromium registers `BrowserCrApplication` as the app class and checks it. Our fork deletes GPUIApplication and the code that registers it. GPUI's per-app pointer becomes a plain global. Activation, open-URL, reopen and quit reach GPUI through a stand-in for Chrome's `AppController`, which Ardia also needed.
- On Windows, Chromium's message pump already delivers GPUI's window messages. It also calls `TranslateMessage` on every one, which GPUI's own loop never does, so in embedded mode GPUI must not translate keys itself, or every typed character arrives twice. The rest of the list is in `third_party/gpui/JAAL.md`.
- The bake-off's `pump.rs`, the `nsapp.rs` protocol patch and the CEF loader are not used by the engine build.

Quitting has one path for the close button, Cmd+Q or Ctrl+Q, the Dock, OS logout and the API. A page's beforeunload or a running download can cancel it. The keep-alive drops only after the quit is committed.

## Windows, pages and overlays

- **Mac.** The window is a Views `NSWindow`. Its content view holds GPUI's Metal view and the page area, which Views hosts with `NativeViewHostMac`. Hit-testing asks GPUI's view first. Ardia needed about 20 lines for that.
- **Windows.** The window is a Views HWND. GPUI renders into `WS_CHILD` HWNDs inside it: the app makes a GPUI window and hands its HWND to the engine (`window_attach_view`), which makes it a child, places it on every layout pass, and keeps it above Chrome's own child windows. A page is an Aura window inside Views, not an HWND (`ui/gfx/native_ui_types.h:123`), so the app never gets a page handle.
- **Pages.** The app gives rectangles: the page rect and the docked DevTools rect. A tab switch is `views::WebView::SetWebContents` on one web view per window, Chrome's own path. If that is slower than the bake-off's 26.9 ms switch, M3 tries one web view per tab.

This changes one thing from the bake-off, where GPUI created the window and the page was a child view in it. Chrome's dropdowns and dialogs find their parent through Views (`ui/views/widget/native_widget_mac.mm:277-308`). A window GPUI created gives them nothing to attach to, so autofill, passkeys, print preview and HTTP auth would each need a patch. Ardia picked a Views window for the same reason. The rest of what the bake-off measured stays: GPUI draws one Metal or DirectX surface, the page is Chrome's native view beside it, and overlays are child windows.

### The Windows layout, decided in M2

M2 tested the two things that were unverified, in the real engine window on Windows 11 build 26200, before building on them ([results](../bakeoff/results/2026-11-10-m2-windows.md)):

| Question | Answer | What showed it |
|---|---|---|
| Does GPUI's DirectComposition surface work in a child HWND of the Views window? | Yes, opaque or see-through, above Chrome's own compositor window | [m2-layout-test-child-hwnd.png](../bakeoff/results/screens/m2-layout-test-child-hwnd.png), [m2-layout-test-see-through-child.png](../bakeoff/results/screens/m2-layout-test-see-through-child.png) |
| Does system blur apply to the command bar's window? | No | The accent policy GPUI asks for draws solid black, for GPUI's pop-up and for a plain Win32 window alike, in a GDI screen copy and through Desktop Duplication. Windows 11's own backdrop gave a flat fill over a striped page: [m2-layout-test-system-blur.png](../bakeoff/results/screens/m2-layout-test-system-blur.png) |

So the plan's layout stands and the fallback (GPUI owns the HWND, the page is a child Views widget) is not needed. What changed is the overlay:

- **Overlays are see-through child windows too**, not owned pop-ups. A child follows the main window with no code, can't get a taskbar entry, and never takes activation from the main window. Its limit is that it can't reach past the main window's edge.
- **The engine blurs the page under an overlay.** `window_attach_view` takes a blur radius and an inset; the engine puts a layer with a background blur in Chrome's compositor, above the page and under the app's window. The app's window is larger than the bar by the inset, so GPUI draws the bar's shadow itself.
- A security prompt still closes any GPUI overlay that would cover it. Not built yet.

Three things a child HWND needs that a top-level window gets for free, all found in M2:

- **Focus.** Windows leaves keyboard focus on a child when the user clicks its already-active parent, so the engine takes focus back on a mouse press on the page. Chrome's text input (TSF) is bound to the thread, not the window, so the engine blurs Chrome's input method while one of the app's views has focus.
- **The wheel.** Windows sends the mouse wheel to the window with keyboard focus, not the one under the pointer. The engine hands a wheel over one of the app's views to that view, and a GPUI child passes a wheel that is not over it back up.
- **Re-entry.** Moving a child HWND sends it `WM_SIZE` at once, and GPUI can't be re-entered while it is inside one of its own updates. So the engine never touches the app's windows from inside an API call: it waits for the next task. A resize by the user places them in the same layout pass as the page.

The window itself has no system title bar (`window_create_with`, `frameless`): the engine gives the title bar's height back to the client area and keeps the sizing borders, so resizing, snapping, the shadow and Windows 11's rounded corners stay. The app draws the three window buttons and starts a drag with `window_begin_drag`.

Keys: the engine asks the app first about reserved shortcuts (Ctrl+T, Ctrl+W, Ctrl+L; Cmd on the Mac) through `BrowserWindow::PreHandleKeyboardEvent`. Everything else goes to the page first, and keys the page leaves come back to the app. Both arrive as `key` events.

### Who draws what

| Surface | Drawn by |
|---|---|
| Sidebar, URL field, command bar, browser menu | GPUI |
| Context menus, select dropdowns, date and color pickers | Chrome. App menu items come through the API |
| Autofill and password dropdowns, passkeys, FedCM | Chrome |
| Tab-modal dialogs: HTTP auth, print preview, JavaScript dialogs, beforeunload | Chrome, using Webium's modal dialog host |
| File pickers, print dialog | The OS, through Chrome |
| Picture in picture | Chrome's own window |
| Fullscreen exit notice, keyboard lock | Chrome, through Webium's exclusive-access context |
| DevTools | Chrome's front end. Docked in our rect, or in Chrome's own window when undocked |
| Extension action popup | Chrome's extension view, anchored to a rect we give |
| Extension side panel | Chrome's extension view, laid out by GPUI |
| Extension install prompt | Chrome's dialog first (its show callback can be replaced upstream, `extension_install_prompt.h:54-61`), then GPUI |
| Extension "added" notice | GPUI |
| Site permission prompts | GPUI, hooked at `CreatePermissionPrompt` |
| Password save and update | GPUI over Chrome's password controller |
| Find bar | GPUI. Chrome's `FindTabHelper` does the finding |
| Downloads list and progress | GPUI over `DownloadManager`. Danger verdicts stay Chrome's |
| Zoom, page info, bookmark star | GPUI, or nothing |
| Settings, extensions, history, downloads pages, Web Store | Chrome pages, opened as tabs |

## Proposal: Draw in-window overlays in GPUI

Use one transparent GPUI child HWND per Views browser window for the sidebar and in-window overlays. Chromium keeps its `WebView`, browser HWND and message loop. Keep fix A as the default and opt into the shared window with a startup switch until it passes the Windows checks. The native drawing research called this kind of layering fix C. M2 has since shown that a transparent GPUI child can blend over Chromium's page. This proposal still needs a full-client input and resize test. [Native drawing research](research/2026-11-07-how-native-apps-draw.html#stack), [M2 layout results](../bakeoff/results/2026-11-10-m2-windows.md)

### What Ardia does

| Source | How it works |
|---|---|
| Windows, [`ad052dc95` (#5118)](https://github.com/ardia-browser/ardia/commit/ad052dc95e18026494460f14d92029c3541e5c1e) | `third_party/gpui/gpui_windows/src/platform.rs` starts GPUI on the host's message loop. `native_views.rs` reparents each page HWND into a clipped host under GPUI's HWND. Pre-translation routes input when GPUI covers a hosted page and preserves the page's capture during a gesture. |
| Windows, [`6584fef41` (#5562)](https://github.com/ardia-browser/ardia/commit/6584fef41cf28df6feeeae9c395959b91544f3ae) | `third_party/gpui/gpui_windows/src/directx_renderer.rs` sets `CreateTargetForHwnd(hwnd, true)` so GPUI's tree draws above its own child HWNDs. Each frame erases the rounded-to-device-pixels page rectangle in the premultiplied swap chain at the page's draw order. A fully opaque erase writes transparent black through blending. Later GPUI draws, including shadows, sit over the page. `shaders.hlsl` supplies the erase mask. The renderer uses the same device edges for the erase and child placement and places the children before presenting. A lower composition target can provide a backdrop while a child has no frame. |
| Windows, [`49372973a` (#6759)](https://github.com/ardia-browser/ardia/commit/49372973a4a499e4272dd9dcbcb07be0932fe55a) | The browser app uses the Windows engine's existing page cutouts. `crates/ardia-ui/src/content/web_slot.rs` records overlay bounds, including paint transforms. `crates/ardia-app/src/reconcile.rs` and `crates/ardia-engine/src/desktop.rs` send them in `tab.show`. The engine's `scripts/windows/engine/src/ardia/win/host.cc` subtracts those regions from the **page HWND** with `SetWindowRgn`. That is a second way to expose GPUI, distinct from erasing GPUI pixels. `crates/ardia-app/src/page_inert.rs` consumes outside presses when they should dismiss the overlay without activating the page beneath. |
| Mac, [tree at `49372973a`](https://github.com/ardia-browser/ardia/tree/49372973a4a499e4272dd9dcbcb07be0932fe55a/third_party/gpui/gpui_macos/src/window) | `third_party/gpui/gpui_macos/src/window/native_views.rs` places hosted `NSView` containers below the GPUI view. Its `hitTest:` uses GPUI's hit test to decide when to send a point to the native container. `third_party/gpui/gpui_apple/src/metal_renderer.rs` and `shaders.metal` erase in scene order, using the native view's clip, shape and opacity. Later GPUI draws can cover those pixels. |

Use these paths as references. If implementation copies Ardia's own Apache-2.0 code, record the source paths and SHAs in `third_party/ardia/NOTICE` and carry the applicable license and notices. Check vendored GPUI files against their own license and provenance. Keep Helium-derived and uBlock code out of the port. [Ardia notice at `49372973a`](https://github.com/ardia-browser/ardia/blob/49372973a4a499e4272dd9dcbcb07be0932fe55a/NOTICE)

### Windows layout and drawing

```text
Views browser HWND, client area                  front to back
  GPUI child HWND                                sidebar, menus, bar, shadows
  Chromium compositor                            blur only beneath overlay bodies
  Chromium compositor                            Aura page, then browser background
```

The top-level Views HWND hosts Chromium's composited output. `PageAreaView` hosts the page in a `views::WebView`, and `NativeViewHostAura` attaches its `aura::Window`. Chromium also creates a `Chrome_RenderWidgetHostHWND` helper for input and accessibility. The helper contributes no page pixels. Keep Views in charge of the WebView, its clip and the browser background. [jaal browser window](../engine/src/jaal/browser_window.cc), [Chromium `NativeViewHostAura`](https://chromium.googlesource.com/chromium/src/+/8954d18543712dc11b97c3aca0a6e714aa2d7dcd/ui/views/controls/native/native_view_host_aura.cc#62), [Chromium legacy input HWND](https://chromium.googlesource.com/chromium/src/+/8954d18543712dc11b97c3aca0a6e714aa2d7dcd/content/browser/renderer_host/legacy_render_widget_host_win.cc#236)

Extend the existing transparent-child path to cover the browser client area. GPUI already clears its target to zero and uses a premultiplied DirectComposition swap chain. Paint the sidebar and other chrome only where they belong, then paint overlays and their shadows over the page. Any untouched page pixels stay clear. If a future GPUI backdrop fills the whole target, erase the page before drawing overlays. Keep `CreateTargetForHwnd(hwnd, false)` for this design. Ardia's `true` changes stacking against children of **its own** target HWND, while the jaal GPUI child can sit above Chromium through the existing child placement and restacking code. No page HWND needs reparenting or clipping. Require working DirectComposition for the new path. If initial setup fails, use fix A for that window. [jaal DirectX renderer](../third_party/gpui/src/platform/windows/directx_renderer.rs), [Microsoft `CreateTargetForHwnd`](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nf-dcomp-idcompositiondevice-createtargetforhwnd)

### Windows input, focus and geometry

- **Confirm the target thread.** `PostBrowserStart` posts `Engine::StartUi` on Chromium's UI thread. `jaal_ui_main` starts GPUI there in embedded mode, and GPUI creates the HWND on the calling thread. The engine creates the Views widget through the same UI-thread API and `AttachView` rejects an HWND from another thread. Chromium creates the legacy page helper synchronously from `RenderWidgetHostViewAura::UpdateLegacyWin` on the browser side. Check the actual thread IDs of the GPUI child, Views host and visible helper in the first Windows test. The page renderer's process does not participate in native hit-testing. [Startup](../engine/src/jaal/main_delegate.cc), [engine API](../engine/src/jaal/engine.cc), [GPUI startup](../crates/jaal-ui/src/lib.rs), [Chromium helper creation](https://chromium.googlesource.com/chromium/src/+/8954d18543712dc11b97c3aca0a6e714aa2d7dcd/content/browser/renderer_host/render_widget_host_view_aura.cc#3418)
- **Route by GPUI hit regions.** On `WM_NCHITTEST`, convert signed screen pixels to child-client coordinates and use the latest completed layout's clipped, transformed hit regions. Return `HTCLIENT` for the sidebar, interactive overlay bodies, and any active scrim. Return `HTTRANSPARENT` for the bare page and shadow-only pixels so Windows can continue to a same-thread Chromium window and Aura can pick the page. Respect the parent's resize and drag bands. Read the hit regions without re-entering the app. Use them in the engine's `AttachedAt` checks too, since the full HWND rectangle would claim every wheel and defeat the parent's drag strip. A modal scrim owns the page region. If an outside click should only dismiss an overlay, handle that press and release without clicking the page underneath. [GPUI window events](../third_party/gpui/src/platform/windows/events.rs), [jaal window message filter](../engine/src/jaal/browser_window.cc), [Microsoft `WM_NCHITTEST`](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-nchittest)
- **Keep input with its current owner.** Honor existing page or GPUI capture until the drag ends or capture is lost. Keep the page-click focus handoff, the thread's TSF blur and refocus, and the reserved shortcut path. Route both wheel axes by the same overlay regions even when keyboard focus is elsewhere. Use the existing forwarding guard to prevent a message loop. Test touch, pen, touchpad gestures and drag-and-drop separately because mouse hit-testing alone does not cover those paths. Where a native input path needs more routing, handle it at the Views host so Aura still targets the page. Keep fix A if page input or native dialogs cannot be preserved. [jaal window message filter](../engine/src/jaal/browser_window.cc), [GPUI window events](../third_party/gpui/src/platform/windows/events.rs)
- **Resolve one layout at each scale.** Views places the WebView and GPUI child from client DIPs in one layout pass. Convert shared edges once with the compositor scale and round the edges together. GPUI updates scale on `WM_DPICHANGED_AFTERPARENT`. Refresh hit regions and blur geometry using the same layout and scale as the GPUI frame, including animation and clip changes. Discard stale geometry on resize, scale change and close. Engine calls that would synchronously send GPUI `WM_SIZE` or focus messages still defer those changes to the next UI task. Chromium and GPUI present independently, so check for exposed seams or mismatched clicks during live resize and mixed-DPI moves. [jaal layout](../engine/src/jaal/browser_window.cc), [GPUI window events](../third_party/gpui/src/platform/windows/events.rs)

### Blur, native prompts and window edges

Start with the current visual design. GPUI's swap chain contains its own drawing and has no texture for the page behind it. Keep Chromium's `SetBackgroundBlur` in `PageAreaView` and move its lifetime from attached HWNDs to overlay bodies. GPUI sends the current set of blur rectangles, radii and clips in client DIPs. Chromium intersects them with the page and paints underneath the GPUI tint, while GPUI paints the shadows. This keeps the existing glass. It costs compositor filter work over changing page pixels and geometry updates when overlays move. Coalesce geometry updates and remove each layer when its overlay closes. Check overlaps for double blur and moving edges for lag. [Current Chromium blur layer](../engine/src/jaal/browser_window.cc), [M2 blur results](../bakeoff/results/2026-11-10-m2-windows.md)

The simpler option is a solid or more opaque GPUI fill plus shadow. It drops per-overlay backdrop filters and their geometry updates, and gives up the view of the blurred page through the card. Keep blur for the first comparison so it measures the windowing change. If the blur costs too much or trails moving cards, the developer can decide whether to drop it.

Keep GPUI overlays inside the client area when their layout fits. For a menu or drag preview that must cross the window edge, keep an owned top-level `WS_POPUP` HWND. Follow the anchor in screen coordinates, respect the monitor's work area and DPI, and close it with the owning browser. Use non-activating behavior for passive popups. Chrome uses popup widgets for menus and keeps ownership of its own prompts and extension popups. Yield to Chrome's dialog and prompt order. Suspend an in-window GPUI overlay that would cover a Chrome prompt or a tab-modal dialog. [Chromium menu host](https://chromium.googlesource.com/chromium/src/+/8954d18543712dc11b97c3aca0a6e714aa2d7dcd/ui/views/controls/menu/menu_host.cc#138), [Chromium popup styles](https://chromium.googlesource.com/chromium/src/+/8954d18543712dc11b97c3aca0a6e714aa2d7dcd/ui/views/widget/widget_hwnd_utils.cc#106)

### Mac mapping

On the Mac port, keep Chromium's Views `NSWindow` and `NativeViewHostMac` in charge of the web contents view. Add a full-client GPUI `NSView` with a transparent Metal layer above the web contents in the same content hierarchy. Paint in the same order as Windows. Give `hitTest:` the GPUI regions and return `nil` on page areas so AppKit can try the content underneath. Keep page and GPUI keyboard focus in the normal first-responder chain. Update the view bounds in points and its layer at the window's backing scale. Check order again when `NativeViewHostMac` reattaches content. Verify Chromium blur reaches the page beneath a Mac overlay before committing to the glass there. Use an owned `NSPanel` for the out-of-window cases that need one. Mac view attachment is part of the port. [Chromium `NativeViewHostMac`](https://chromium.googlesource.com/chromium/src/+/8954d18543712dc11b97c3aca0a6e714aa2d7dcd/ui/views/controls/native/native_view_host_mac.mm#123), [Ardia Mac native views](https://github.com/ardia-browser/ardia/blob/49372973a4a499e4272dd9dcbcb07be0932fe55a/third_party/gpui/gpui_macos/src/window/native_views.rs), [Ardia Metal erase](https://github.com/ardia-browser/ardia/blob/49372973a4a499e4272dd9dcbcb07be0932fe55a/third_party/gpui/gpui_apple/src/metal_renderer.rs#L1971)

### Build order and estimates

| Step | Size | Stop when |
|---|---|---|
| 1. Prototype a full-client transparent child on Windows under a proposed `--jaal-overlays-in-gpui` switch. Draw a sidebar and test overlay over a live WebView. Add the same-thread check and point-based input routing. | 1 to 2 engineering days | Live page pixels, real mouse input and both wheel axes work on either side of the overlay. Confirm focus and resize before migrating UI. |
| 2. Host the command bar in the sidebar's GPUI window. Publish hit regions and blur bounds from its layout. Reuse its view and state, and keep the fix A window as the alternate host. | 2 to 4 days | Open, type, choose a result, dismiss and refocus the page. The same checks pass with the switch off. |
| 3. Move in-window menus, popovers and the find bar into that window. Add outside-press and modal rules, keep the owned popup path for out-of-window UI, and verify Chrome prompt order. | 3 to 5 days | The last in-window overlay closes cleanly and native popups retain their owner, focus and positioning. |
| 4. Run the Windows matrix below and fix regressions. | 2 to 3 days | Both modes pass, and the benchmark comparison supports making the shared GPUI window the default. Keep fix A available until that decision. |
| 5. Reuse the overlay views and hit regions during the Mac port. Add `NSView` hosting and run the equivalent visual and input checks. | 2 to 4 days after GPUI view attachment works | The page, overlays and Mac native prompts stack correctly during resize, display changes and fullscreen. |

### Verification before changing the default

- Run M2 acceptance with fix A and with the shared window. Keep its user-facing assertions for keyboard and page input, dialogs, blur, shadow, window motion and fullscreen. In the shared path, closing the bar must remove its pixels, hit regions and blur and return focus, with the one GPUI child still alive. The existing HWND-count assertion continues to cover fix A. In the shared path check the sidebar and bar bounds in the composed window. Inspect real captures during tab switches, sidebar moves, live resize and fullscreen changes. [M2 acceptance](../engine/scripts/acceptance-m2.ts)
- Run the overlay and native popup checks linked below in both modes. Keep their background launch behavior. Where a check finds the bar by its HWND dimensions, target the shared child and assert the same visible result at the new bounds. Checks that post directly to an HWND or use DevTools bypass OS hit-testing. Add a foreground test that uses real pointer input at screen points to prove the transparent route, the overlay route and the outside-click rules. [Address bar](../engine/scripts/check-address-bar.ts), [suggestions](../engine/scripts/check-suggestions.ts), [compact mode](../engine/scripts/check-compact.ts), [find](../engine/scripts/check-find.ts), [downloads](../engine/scripts/check-downloads.ts), [site controls](../engine/scripts/check-site-panel.ts), [Library](../engine/scripts/check-library.ts), [sidebar menus](../engine/scripts/check-sidebar.ts), [sidebar side](../engine/scripts/check-sidebar-side.ts), [browser tools](../engine/scripts/check-tools.ts), [native prompts](../engine/scripts/check-prompts.ts), [extension shortcuts](../engine/scripts/check-extension-shortcuts.ts), [popup close](../engine/scripts/check-popup-close.ts)
- Exercise the input and stacking failure cases. Start a drag on each side and cross the boundary. With the command bar focused, wheel the page beside it and type into the bar. Test pen, touch, touchpad scroll and pointer lock. Compose with an IME in both a page field and the bar. Test a page modal, a Chrome prompt, a popup crossing the edge and the top resize band. Move an open overlay across displays at different DPI, including negative screen coordinates. Verify the rendered pixels and targets agree through animation, live resize and GPU recovery. If DirectComposition fails to initialize, check that fix A opens without a full-client child left over.
- Run `bun engine/scripts/bench.ts --runs 5` before and after, on the same idle laptop with the same release engine, page fixture, window size, display scale and refresh rate. Use both modes of the same build where practical to isolate the switch, and save each JSON result before the next run overwrites it. Report median and range for private working set, idle CPU and the 5,000-row scroll run, plus the script's start metric. A full-client swap chain can use more GPU memory even if there are fewer HWNDs. The benchmark's private working set omits GPU allocations, and its scroll run does not open a blurred overlay. Check GPU memory separately and profile animated overlays over a scrolling page if filter cost drives the decision.

## The C API

`jaal_engine.h` is the only thing that crosses between engine and app. `jaal_engine_get_api(abi_major, struct_size)` returns a table of functions, and a mismatch stops the app before any profile opens. Rust gets bindgen bindings in `jaal-engine-sys` and a safe wrapper in `jaal-engine`. No C++, Objective-C or Rust types cross.

Rules:

1. Every call happens on the UI thread. Debug builds check it.
2. The engine never calls the app back from inside a call. Replies and events are posted as tasks and arrive at the top of the loop, so GPUI never sees a callback while it is in the middle of an update. The one exception is the reserved-shortcut question above, because Chrome's key path is synchronous.
3. Handles are a slot plus a generation. A handle used after its `*_removed` event returns `JAAL_ERR_GONE`. Chrome's tab and window IDs travel as separate fields for extension-facing features.
4. Calls made every frame or every tab switch take C structs. Rare calls (passwords, history, bookmarks, site settings) take JSON in and return JSON out, with an `error` field on failure.
5. Strings passed in are borrowed for the call. Strings passed out are valid during the callback, and Rust copies what it keeps. Secrets go through a separate call whose buffers the engine wipes. Favicons and thumbnails come as image IDs, not base64. A tab event names its favicon's ID, and the app copies the pixels with `image_copy` only when the ID changes. A favicon is a few kilobytes, so a copy is simpler than a lock and release pair; thumbnails can add one if copying them shows up in a profile.
6. Chrome owns the one tab model. Popups, tabs made by extensions and restored tabs arrive as `tab_inserted` events with their opener and disposition. The app never recreates a tab by loading its URL, which would lose POST bodies and opener links.
7. Results have a status: ok, invalid, gone, cancelled, unsupported, denied, internal. An unfinished feature returns unsupported, never an empty success.

| Domain | Calls (examples) | Events (examples) |
|---|---|---|
| Engine | `abi_version`, `quit`, `set_event_sink` | `started`, `will_quit`, `quit_cancelled` |
| Profiles | `load`, `open_private`, `release`, `delete`, `clear_data` | `profile_loaded`, `profile_destroyed` |
| Windows | `create`, `native_handles`, `set_page_rect`, `set_devtools_rect`, `fullscreen`, `close` | `close_requested`, `closed`, `fullscreen_changed`, `key_event` |
| Tabs | `open`, `close`, `activate`, `move`, `duplicate`, `restore_closed`, `discard`, `set_muted`, `thumbnail` | `tab_inserted`, `tab_removed`, `tab_state` (URL, title, loading, security, audio), `tab_crashed` |
| Navigation | `load`, `back`, `forward`, `reload`, `stop`, `entries`, `suggest` | `nav_committed`, `nav_error`, `status_text` |
| Find and zoom | `find_start`, `find_next`, `find_stop`, `zoom_step`, `zoom_set` | `find_result`, `zoom_changed` |
| Downloads | `list`, `pause`, `resume`, `cancel`, `open`, `reveal`, `remove`, `resolve_warning` | `download_changed`, `download_removed` |
| Permissions and sites | `permission_resolve`, `site_settings_get`, `site_settings_set`, `clear_site_data` | `permission_request`, `permission_invalidated` |
| Extensions | `list`, `set_enabled`, `uninstall`, `install_unpacked`, `install_prompt_reply`, `action_run`, `action_popup_open`, `side_panel_open` | `ext_changed`, `ext_action_state`, `ext_install_prompt`, `ext_installed` |
| DevTools | `toggle`, `inspect`, `set_dock` | `devtools_dock_changed` |
| Prompts | `prompt_reply` | `password_save_prompt`, `external_app_prompt`, `popup_blocked` |
| Menus and commands | `execute` (any Chrome command: print, save page, view source) | `menu_command` |
| Fullscreen, PiP, media | `fullscreen_exit`, `pip_request`, `media_command` | `pip_changed`, `media_state` |
| Data | `history_query`, `bookmarks_*`, `import_*`, `passwords_*`, `autofill_*`, `settings_*` | change events |

Profiles start simple: one profile per window, with private windows separate.

Built so far: the engine, window and tab calls of M1, and M2's page placement, the app's views (`window_attach_view`, `window_update_view`, `window_detach_view`), `window_focus_page`, `window_set_state`, `window_create_with`, `window_set_style`, `window_begin_drag`, `tab_navigate` and `set_shortcut_filter`, with the `key` and `window_state` events. Placements work like CSS absolute positioning (edges and sizes in DIPs), and the engine applies them again on every resize, so the app never chases the window. ABI 1.2 adds tab favicons: the `favicon` image ID on tab events and `image_copy`, which hands over BGRA pixels at the window's scale. ABI 1.3 adds extensions: `extensions_list` (JSON, with each action's icon as an image ID, its badge and whether it is pinned), `extension_set_pinned`, `extension_run_action`, which runs the action as a click on Chrome's button does and opens the popup below a rectangle the app names, and the `extensions_changed` event. ABI 1.4 adds Chrome's session and closed-tab restore: `window_restore_session` brings the profile's last session back into a window (and turns on Chrome's "Continue where you left off", which keeps session cookies), with a `session_restored` event after the tabs, and `tab_restore_closed` reopens what was closed last into the window the app names, never into a new one. A hook keeps a profile's last window, and the windows a quit closes, out of the closed tabs: the session brings those back, and Ctrl+Shift+T would reopen them twice. ABI 1.5 adds what the sidebar's spaces need: the tab's `index` on `tab_inserted` and a `tab_moved` event, so the app knows the window's tab order and can match restored tabs to the places it saved; `window_closing` on `tab_removed`, so tabs that leave with their window aren't taken for closed ones; `tab_move`; and `window_profile_dir`, the folder where the app keeps its sidebar file. ABI 1.6 adds find in page: `tab_find` searches the tab's page as Chrome's find bar does (highlights, the next or previous match, case), `tab_find_stop` ends it and keeps the selected match selected, and a `find_result` event carries the count and which match is selected. ABI 1.7 adds `window_set_prompt_anchor`: Chrome's own prompts (a site asking for notifications or the camera, "Save password?", "Save address?", "Save card?") hang from the rectangle the app names, its address field. The engine places an empty view there and answers Chrome's two questions about anchors with it: the location bar's chip anchor (permission prompts) and a toolbar button provider (password and autofill prompts), with Chrome's own autofill bubble handler on top. ABI 1.8 adds downloads, which Chrome only shows through BrowserView: `downloads_list` gives a profile's recent downloads as JSON (name, site, state, bytes, time left, whether Chrome holds it as dangerous), `download_act` opens, shows, cancels, pauses, resumes, keeps, discards or removes one through Chrome's own download commands, and the `downloads_changed` and `download_started` events say when to look again and when Chrome would open its download bubble. ABI 1.9 adds `window_set_paint`, a space's look painted behind the page and the app's views in place of `window_set_style`'s gradient: a base color, up to four linear or elliptical gradients, scattered stars and film grain, at an opacity. Under full opacity the engine spreads Windows' acrylic backdrop over the whole window (`DwmExtendFrameIntoClientArea` and `DWMWA_SYSTEMBACKDROP_TYPE`), so the blurred desktop shows through; Chrome already draws the window's contents with alpha for its native frame. It also adds what the sidebar's media player needs: `audible` and `muted` on tab events, and `tab_media`, which pauses, plays or skips through the page's media session and mutes or unmutes the tab. ABI 1.12 starts importing from other browsers on the same computer, for the setup window (research: [browser import](research/2026-12-04-browser-import.md)). `import_scan` looks, off the UI thread, for Chrome (and its Beta, Dev and Canary), Chromium, Edge, Brave, Vivaldi, Opera, Helium, Arc, Dia, Firefox and Zen, and `import_sources` lists each one's profiles with their names, account, avatar, bookmark and history counts, and whether their passwords are readable or locked by Chrome's app-bound encryption, plus the default browser and the one used last. `import_start` brings one profile's bookmarks (under "Imported from <browser>" in Chrome's bookmarks), history, default search engine and, from Arc, its spaces, folders, pinned tabs and favorites, which go back to the app as JSON since the app owns spaces. jaal reads Chromium-family JSON in place and copies SQLite databases before opening them. Firefox and Zen go through Chromium's own `FirefoxImporter`, also on a copy. `import_passwords_csv` runs Chrome's password CSV importer on a file the user exported. Progress comes through `import_status` and the `import_progress` event. The `JAAL_IMPORT_ROOTS` variable points all of it at a fake AppData, which `engine/scripts/check-import.ts` builds, so no check reads a real browser.

ABI 1.13 adds `set_default_search` for setup's built-in search engine choices. It selects the provider through Chromium's TemplateURLService for the window's profile. `search_url` expands typed queries with that provider, including an imported engine. `tab_open_typed` opens an address-bar URL in a new tab with Chromium's typed transition, so visiting it can contribute to inline history completion.

In 1.14, Firefox and Zen passwords come over the way Chrome's own Firefox import brings them: the `passwords` item copies `logins.json`, `key4.db` and `cert9.db` with the rest of the profile and runs Chromium's `FirefoxImporter`, whose `NSSDecryptor` loads the browser's own `nss3.dll`. The scan finds that DLL in the folder the profile's `compatibility.ini` names (`LastPlatformDir`), or else through the browser's App Paths entry. Before setup sees the list, the scan asks the profile import utility process whether a Primary Password locks `key4.db`. The patch `firefox-primary-password-check.patch` adds that call to Chrome's `ProfileImport` service, and it uses Firefox's own test (`PK11_NeedLogin` and `PK11_NeedUserInit`), so it asks for no password and decrypts nothing. A locked profile reports `primary_password` and can't request `passwords`. Setup sends that user to a CSV export instead.

## Where the code lives

The engine's source goes in this repo under `engine/`. The Chromium checkout stays outside the repo (`C:\src\chromium` on the laptop), and scripts recreate it from the lock file. One PR can change the C header and the Rust wrapper together, and UI agents never need the checkout.

```
engine/
  chromium.lock            Chromium version, DEPS hash, toolchain, PGO inputs
  public/jaal_engine.h     the C API and its ABI version
  src/jaal/                our window class, delegates, hooks.h, C API, renderer client
  src/chrome/browser/jaal/ service calls: passwords, history, downloads, extensions
  patches/series           application order
  patches/jaal/            our hooks and GN wiring only
  patches/privacy/         picked ungoogled-chromium patches, unchanged
  patches/upstream/        Chromium fixes from after our milestone; drop each at the rebase that has it
  patches/PICKS.md         why each privacy patch is in, its upstream hash and licence
  args/                    GN args per OS, CPU and build kind
  scripts/                 sync, apply, check, build, package (bun)
  test/                    pages the acceptance run loads
crates/jaal-engine-sys/    bindgen output
crates/jaal-engine/        safe Rust API
crates/jaal-ui-hello/      the M1 test UI: one window, one tab
crates/jaal-ui/            the UI on GPUI: sidebar and command bar (jaal_ui.dll)
```

Rules:

- Hooks are `g_jaal_*` function pointers declared in one header, `hooks.h`. A null hook means stock Chrome. Chrome's file and our layer both include the header, so a changed signature fails to compile.
- New behaviour lives in our folders. Chrome's own files get hooks, and a guard where Chrome would otherwise do something wrong for jaal (one so far, from the Webium audit).
- One ordered patch series. A patch that needs fuzz to apply fails the step.
- `scripts/check` applies the series to a clean copy and byte-compares every touched file with the tree we built. CI runs it on every engine PR.
- Binary files are replaced by path, never patched.
- Nothing writes into the signed app bundle at run time. Ardia found Chrome writing extension rule indexes into the extension's own folder.
- The Safe Storage keychain name is chosen once and never changed, because every saved password and cookie is encrypted with it.
- Size: under 400 changed lines in Chrome's own files at bake-off parity. Over 30 files or 1,500 lines triggers a design review. Our own code is reported separately.

### Privacy patches

The library comes up on unmodified Chromium first. Then privacy patches go in one concern at a time, so each failure has one cause.

| | Patches (exact names checked at import) |
|---|---|
| Take | Domain reliability uploads off, WebRTC log uploads off, network time off, Google host detection off, missing-API-key warning off, default bundled extensions off (keeping the Web Store installer), Manifest V2 support kept for full uBlock Origin |
| Reject | Domain substitution (breaks the Web Store and extension updates), `disable-webstore-urls`, `disable-gcm`, download quarantine off, Safe Browsing off, binary pruning |
| Never | Helium's own patches. They are GPL-3.0 |

Every pick has a row in `PICKS.md`: upstream commit and hash, licence, reason, what it removes, and when we'd drop it.

### Keeping up with Chrome

Chrome ships a new milestone to stable every two weeks and refreshes stable weekly. An extended stable channel on Windows and Mac moves every eight weeks instead (`docs/process/release_cycle.md:8-25` in the Chromium tree). A weekly refresh stays on the same milestone, so our patches should apply as they are. A new milestone is the real work.

We pick the cadence when jaal is first published, with Depot doing the builds. Until then the engine stays on one milestone. M9 rehearses a full rebase so we know what one costs before choosing.

## Build and ship

| Machine | Role |
|---|---|
| Windows laptop | Where engine work happens. Builds and tests Windows. Plain Chromium 156 is building there now (step M0). 16 threads, 15 GB RAM, about 220 GB free after the 2026-11-09 cleanup |
| Depot | Builds Mac, because Chromium's Mac build needs macOS and Xcode. Also official builds (ThinLTO plus PGO) for both OSes |
| Mac mini | Runs and tests the Mac builds Depot makes. It doesn't build Chromium |

Two build recipes:

- Development: non-official, symbols off, fast relinks.
- Release: `is_official_build=true`, `chrome_pgo_phase=2` with Chrome's own profiles, `proprietary_codecs=true`, `ffmpeg_branding="Chrome"`, `enable_widevine=true`, our branding file, no Google API keys, symbols in a separate archive.

Each build is published as `jaal-engine-<chromium>-<n>-<os>-<arch>` (`engine/scripts/package.ts`; the Depot workflows and their setup are in [depot.md](depot.md)). Each archive has the exe, engine library, helpers and resources, an empty slot for the UI library, `jaal_engine.h`, and a manifest with versions and a hash per file. The UI side pins one archive in `engine.lock`, and a bun script downloads it, checks the hashes, drops in the UI library, and ad-hoc signs it for local runs.

First targets are `macos-arm64` and `windows-x64`. Intel Macs come later as their own target and test run. The ardia-intel-mac fork doesn't help with that: its README still says "Apple Silicon only" and its build sets `target_cpu="arm64"`.

Signing and installers:

- Mac: Developer ID for the app, framework and every helper, hardened runtime, notarization. The keychain identity is fixed before real user data exists.
- Windows: Authenticode on every executable and the installer. Chrome's exe keeps the sandbox, so `--no-sandbox` never ships. Chrome's `mini_installer` is the starting point, with our own small updater for the first release.

Features that need someone else's permission are tracked one by one, and each blocks its own "as good as Chrome" claim until it passes:

- **Widevine.** Apply early, because the licence and VMP signing take time.
- **Safe Browsing.** Keep the plumbing and get API access.
- **Translate.**
- **Cast.**
- **Push notifications.**
- **Sync.** We build our own. Google closed Chrome Sync to other browsers.

### Running the browser checks

Build `jaal_ui.dll` with `cargo build -p jaal-ui --release`. Run `bun engine/scripts/mirror-engine.ts` to pair it with the built Chromium engine without replacing a shared DLL. Point `JAAL_ENGINE_OUT` at `target/engine-mirror` and run:

```powershell
$env:JAAL_ENGINE_OUT = (Resolve-Path target/engine-mirror).Path
bun engine/scripts/checks.ts
bun engine/scripts/checks.ts --only address-bar,sidebar --jobs 1
```

Run the nightly soak on its own with `bun engine/scripts/check-daily.ts`.

Each attempt runs on its own inactive Windows desktop at below-normal priority. Chromium and the local fixture servers bind their own ports. Up to three checks share the laptop across worktrees, with at most one worker per four available CPU threads. The runner budgets 1 GiB per check and leaves 2 GiB for the laptop. Use `--jobs 1` when investigating a failure on its own. Keep the foreground acceptance runs and performance benchmarks separate from the browser suite.

The runner stops each process tree when its check ends. Each check has a 180-second limit, adjustable with `--timeout SECONDS`. A failed attempt runs once more on its own. `FLAKY` means only the retry passed. Both `FAIL` and `FLAKY` return a nonzero exit code for the suite.

The summary prints a log directory under `target/profiles/check-runs/`. Each log points to its own profile, fixtures and screenshots under `target/profiles/`. Restarts within one attempt keep that profile. You can remove the profiles from finished runs when you no longer need the artifacts.

`bun run check` runs on GitHub's standard Linux runner for pull requests and changes to `main`. It covers Rust formatting, Clippy, Rust tests and the Bun script tests without building Chromium. The Depot release builds still start by hand.

Keep `libc` at the version in `Cargo.lock` until GPUI's tar reader updates `xattr`. The older `xattr` uses `ENOATTR` on Linux, which `libc` 0.2.191 dropped. See the [GPUI issue](https://github.com/zed-industries/gpui/issues/12).

## Milestones

| | Milestone | Passes when |
|---|---|---|
| M0 | Plain Chromium builds | **Windows passed 2026-11-09** ([results](../bakeoff/results/2026-11-09-m0-windows.md)): the laptop's `chrome` build opens a local test page with the sandbox on and exits cleanly, with a screenshot. Still open: Depot builds the same for Mac, and it runs on the Mac mini |
| M1 | Library bootstrap, on Windows | **Windows passed 2026-11-09** ([results](../bakeoff/results/2026-11-09-m1-windows.md)), with Chrome's file names kept for now. `JaalMainDelegate`, the `IsWebUIBrowserEnabled()` hook, the exe and engine and UI library layout, and a 50-line Rust UI library that opens one window and one tab through the C API. The window has no Chrome toolbar or tab strip, helper processes never load the UI library, a wrong ABI is refused before any profile opens, and quit and cancelled quit both work |
| M2 | GPUI inside the engine, on Windows | **Windows passed 2026-11-10** ([results](../bakeoff/results/2026-11-10-m2-windows.md)); IME and mixed DPI are not checked, since the laptop has neither an IME nor a second monitor. The 5,000-row sidebar renders in our window. Page input, shortcuts, a file picker and a tab-modal dialog work. The command bar draws over the page with blur and shadow. Moving, resizing, minimizing, maximizing and fullscreen keep everything in place. A stack sample shows Chromium's pump, not GPUI's loop. The child-HWND layout held, so the fallback is not needed |
| M3 | GPUI on the engine | The Windows browser runs GPUI and native page views on jaal's Chromium engine. The CEF comparison ended with the [UI bake-off](bakeoff.md). M8 tracks browser performance. |
| M4 | Lifecycle | `window.open`, `target=_blank`, Cmd-click and a POST form all arrive as tabs with their opener. Beforeunload cancels a close and a quit. A renderer crash leaves the browser up. Session restore and private windows work, and an extension's `chrome.windows.getAll` lists exactly our windows and tabs |
| M5 | Extensions | See "Extensions that must work" below. Every check passes on Windows |
| M6 | Essentials | Every row of the essentials checklist in `plan.md` has a check and a screenshot, or a written reason it waits |
| M7 | Privacy and content blocking | The privacy series replays without fuzz. An idle profile sends no unwanted Google traffic. uBlock Origin matches Helium on a blocking test set |
| M8 | Performance | jaal beats Chrome, Helium, Arc and Dia on start, memory, idle CPU, tab switch, scroll and resize. Release builds, 5 runs each, median and spread, same machine, nothing else heavy running, each browser on a fresh profile. On the Mac, Ardia joins the list |
| M9 | Rebase rehearsal | Move to the next Chrome milestone using only committed scripts, and record the hours it took |
| Mac | The Mac port | After the Windows milestones. Depot builds the engine for `macos-arm64`, GPUI's embedded mode gets its Mac half (see "Process and startup"), and every milestone's checks above run again on the Mac mini |

After the Mac port, `plan.md`'s order continues: good UX, ship, fix bugs, then AI.

## Extensions that must work

uBlock Origin and 1Password must work exactly as they do in Chrome, and so must most popular extensions. Each line below is an M5 check on Windows, and again at the Mac port.

- **uBlock Origin, the full version.** It is a Manifest V2 extension, and Chrome has turned Manifest V2 off. One ungoogled-chromium patch keeps it on. Passes when it installs from the Web Store, blocks every ad request on a local ad test page, and its popup and dashboard open.
- **1Password, with the desktop app.** The extension alone signs in and fills like in Chrome. Unlocking through the desktop app uses native messaging, which needs three things Ardia already found:
  - Chromium only looks for native messaging host files in its own folders, where 1Password doesn't put one. At launch, the engine copies the installed password managers' Chrome host files into jaal's folder, as Ardia's `ArdiaNativeMessaging.mm` does.
  - 1Password's helper checks the signature of the browser that started it. On the Mac the user adds jaal once in 1Password › Settings › Browser › Add Browser, and the app must be in Applications. The Windows behaviour is unverified.
  - After an unlock, 1Password reopens its popup with `chrome.action.openPopup()`. That call failed in Ardia with "Browser window has no toolbar" until Ardia fixed it, so it gets its own test.

  Passes when the desktop app unlocks the extension, a login fills on a test page, and the popup comes back after the unlock.
- **Popular extensions.** Bitwarden, Dark Reader, Grammarly, React DevTools, Return YouTube Dislike, SponsorBlock, Google Translate, Honey, Loom and Wappalyzer cover popups, side panels, content scripts, DevTools panels, context menus and native messaging. Passes when each installs from the Web Store and does its main job on a test page. The list grows with every extension a user reports.

## Risks, worst first

1. **Laptop build time.** The laptop has 15 GB of RAM, and the first full build takes hours. Incremental builds after it should take minutes, but every engine change waits on them. Depot takes the official and Mac builds.
2. **Webium side effects.** We reuse code from a Chrome experiment and answer its check for our windows. M2 audits every caller. If Google removes Webium, we keep our copies of its helper classes and add the guards ourselves, which is where Ardia is today.
3. **Windows layout.** Settled in M2: GPUI draws in child HWNDs and the engine does the blur. What is left is what M2 could not check: an IME typing into a GPUI view, and a second monitor with another DPI.
4. **External services.** Widevine, Safe Browsing, Translate and Cast each need Google's or a licensor's agreement. Until then, "never worse than Chrome" is false for that feature, and we say so.
5. **Chrome surfaces that expect a toolbar.** Extension popups with no active tab, the extensions menu, the "added" bubble. Ardia hit a crash in `chrome.action.openPopup`. We test these on day one.
6. **Keys, IME and accessibility** across GPUI's view and Chrome's window. Hidden test runs can't prove these, so a person checks VoiceOver and Narrator at M3 and M6.
7. **Saved data.** A changed signing identity or keychain name can lock users out of their passwords. We fix both before storing real data, and test signed upgrades with seeded data.
8. **GPUI fork drift.** Every change in `third_party/gpui` keeps its `jaal:` marker and a line in `JAAL.md`. We try to upstream "render into an existing view" to gpui-ce.

## Where the two plans differed

| Question | Fable | Astra | We picked | Why |
|---|---|---|---|---|
| Where our window class starts | Chrome's `WebUIBrowserWindow`, with the `kWebium` flag on | Our own adapters; Webium not considered | Webium's code, with the flag off and one hook on its check | It exists in our exact Chromium (`chrome/browser/ui/webui_browser/`, 37 files) and already guards the spots Ardia hooked by hand. The flag itself also adds a renderer add-on to every page and turns off the sad-tab page |
| Threads | Every call on the UI thread; replies may arrive before the call returns | Calls from any thread; replies always later | UI thread only, replies always later | GPUI already runs on the UI thread, so cross-thread calls buy nothing. A reply during a call would break GPUI's borrow rules |
| Where engine source lives | A separate `jaal-engine` repo | `engine/` in this repo | `engine/` here | The 40 GB checkout is outside the repo either way, and one PR can change the header and the Rust side together |
| How often to rebase | Monthly | Every two-week milestone plus weekly refreshes | Decided at first publish | Chromium's release doc confirms the two-week cycle. Depot does the builds; M9 measures what one rebase costs first |
| Diff budget | Under 400 changed lines in Chrome files | Review at 30 files or 1,500 lines | Both: 400 is the goal, 1,500 triggers review | |
| Privacy patches | Picked list from the start | Library on unmodified Chromium first | Unmodified first, then one concern at a time | A failure then has one cause |
| Tab changes | Plain events | Numbered transactions with conflict checks | Plain events for now | One thread already orders every event. Numbered transactions come back if a race shows up |
| Ardia's code | Ideas only | Ideas only | Ideas only | Ardia is GPL-3.0. jaal keeps its licence choice open |

## Decided by the developer (2026-11-09)

- Engine work happens on the Windows laptop. Mac and official builds run on Depot.
- The whole app is built on Windows first. Every milestone passes there, and the Mac is one port milestone later ("since we complete we will build the whole app on windows first then care about mac later").
- Keep Manifest V2 so the full uBlock Origin runs. 1Password and most popular extensions must work as in Chrome.
- The rebase cadence is decided when jaal is first published.

## Decided by the developer (2026-11-10)

- The M8 performance targets are Chrome, Helium, Arc and Dia. Chrome and Helium take a throwaway `--user-data-dir`. Get the developer's go before measuring Arc or Dia on their own profile.
- A fair comparison needs an optimized engine build (official build flags, PGO, ThinLTO). The dev build's numbers are a baseline, not a result.
