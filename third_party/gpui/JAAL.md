# gpui 0.2.2, vendored

This is gpui 0.2.2 from crates.io, used by the workspace through
`[patch.crates-io]` in the root `Cargo.toml`. `jaal-ui` builds against
this copy.

Changes from upstream, each marked `jaal:` in the code:

- `Cargo.toml`: the `[[example]]` and `[[test]]` tables are gone, since the
  examples and tests aren't vendored.
- BGRA surfaces (`Window::paint_surface_clipped`, `scene.rs`,
  `metal_renderer.rs`, `shaders.metal`): upstream's surface element only
  takes NV12 video frames and asserts on anything else. Chromium's
  offscreen pages arrive as BGRA IOSurfaces, so gpui-b needs a BGRA path,
  sampled in place with no copy, cut to a rounded clip (upstream has a TODO
  for surface corner radii), and an optional one-pass blur so the page can
  be drawn again, blurred, behind the command bar. NV12 drawing is
  unchanged.

- `src/platform.rs`, SVG images: `Image::to_image_data` handed resvg's
  premultiplied RGBA to a renderer that expects straight BGRA, as every
  other format is converted to, so a colored SVG image showed with red and
  blue swapped. jaal's planet icons are colored SVG images.

- `src/window.rs`, `Frame::clear`: test builds now clear `debug_bounds`
  with the rest of the frame. Upstream keeps every selector ever drawn, so
  `VisualTestContext::debug_bounds` still found an element after it was
  gone.

- `src/taffy.rs`: two float literals typed as `f32`. Rust 1.99 warns about
  the untyped ones, and as a path dependency gpui's warnings now show.

- Windows child windows below child HWNDs (`directx_renderer.rs`): the
  DirectComposition target is created not topmost, so child windows of a GPUI
  window (gpui-a's CEF pages) show above GPUI's drawing instead of under it.

- Embedded mode (`Application::run_embedded`, `Platform::run_embedded`): GPUI
  starts on the host's UI thread and returns control to Chromium's event loop.
  On macOS, `platform/mac/platform.rs` observes keyboard layout changes while
  Chromium owns `NSApplication` and its delegate. On Windows, the changes
  are in `platform/windows`:
  - `platform.rs`: `run_embedded` does what `run` does (the launch callback,
    the vsync thread) without the loop, and sets `EMBEDDED`. The
    `Application` is leaked, because nothing blocks to keep it alive.
  - `events.rs`, keys: Chromium's loop calls `TranslateMessage` on every
    message before dispatching it. GPUI's own loop doesn't, and translates a
    key down itself when nothing handled it. Embedded mode never translates,
    and removes the queued `WM_CHAR` (or `WM_SYSCHAR`) when GPUI handled the
    key. Without this every typed character arrives twice.
    For system keys, GPUI also reads the Alt bit carried by Windows in the
    key message. This preserves Alt+Enter in a background window while
    keeping the keyboard layout's AltGr handling.
  - `events.rs`, child windows: the engine makes a GPUI window a `WS_CHILD`
    of its own window. A child never gets `WM_ACTIVATE` or `WM_DPICHANGED`,
    so `WM_SETFOCUS` and `WM_KILLFOCUS` drive the window's active state and
    `WM_DPICHANGED_AFTERPARENT` updates its scale. Windows sends the mouse
    wheel to the window with keyboard focus, so a child with focus passes on
    a wheel whose pointer is outside it, and the host's content scrolls.
  - `window.rs`: `activate` on a child window only takes keyboard focus. The
    host places and shows it.

- Hover after the pointer leaves (`platform/windows/events.rs`): on
  `WM_MOUSELEAVE` upstream only flips the window's hovered flag, so the
  element under the pointer stays drawn as hovered. The window now also gets
  a `MouseExited` event with where the pointer went, as on the Mac.

- Shadows at a clip's edge (`scene.rs`): upstream drops a primitive whose
  box is outside the content mask. A shadow draws up to three blur radii
  past its box, so its blur could reach into the mask and still be dropped,
  which left a hard cut. The test now uses the box plus that margin. jaal's
  command bar shows its shadow through clipped openings and needs this.

- Shared Windows overlay (`window.rs`, `platform.rs`, `platform/windows`):
  an embedded window can publish overlay body bounds and clips with the
  completed GPUI frame. The native window reads the cached geometry for
  hit-testing and wheel routing. It clears the cache on size or DPI changes.
  The overlay requires DirectComposition. The browser can fall back to its
  dedicated windows if DirectComposition setup fails.

- Truncated text (`elements/text.rs`, `TextLayoutInner::truncate_width`):
  upstream caches a text's measured size by its wrap width only. Text that
  doesn't wrap (`truncate()` sets `whitespace_nowrap`) has no wrap width, so
  the first measure, which taffy takes with no width limit, is reused when
  the text is later measured inside a `max_w` or a shrunk flex item. The
  text is then never cut, and the overflow clip cuts it mid-letter with no
  ellipsis. The cache now also keys on the width the text was cut to. The
  composer's tab chips and the sidebar's tab titles need this.
  Upstream has fixed it when the cache check in `TextLayout::layout` (the
  `if let Some(text_layout) = ...` before `line_wrapper.truncate_line`)
  compares the truncation width too. Check by dropping this change and
  shooting the composer with two `@` tabs
  (`bun engine/scripts/screens.ts --composer`): the chip titles and long
  sidebar tab titles must still end in "…".
  Each measure cuts its own copy of the text's runs. Measured again under a
  wider width, runs already cut to the narrower one no longer add up to the
  text, and DirectWrite's `layout_line` sliced a title mid-character and
  panicked, so dragging the sidebar wider crashed alpha.3 and alpha.4.
  `engine/scripts/check-sidebar-wide.ts` drags it wider over titles that
  mix ASCII and emoji.

- Frames on demand on Windows (`platform/windows/vsync.rs`, `platform.rs`,
  `window.rs`, `events.rs`; `PlatformWindow::schedule_frame`,
  `Window::wants_frame`, the end of `App::flush_effects`, the
  `ValidateRect` order in `draw_window`): upstream's VSync thread invalidated
  every window at every vblank, so an idle sidebar woke Chromium's UI
  thread 60 or more times a second. A window now asks for a frame when it
  is dirty, has a next-frame callback, has a frame to present, or had
  input in the last second, and the VSync thread sleeps until one asks. It
  still wakes once a second to notice a lost GPU device. The design follows
  Ardia's `gpui_windows/src/fast/frame_schedule.rs`. Other platforms keep
  their own frame source and ignore `schedule_frame`.

Everything else is upstream. Keep changes small and marked, so moving to a
newer gpui means re-applying a short list.
