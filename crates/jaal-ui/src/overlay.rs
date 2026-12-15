use gpui::{App, Entity, Render, Window, WindowHandle, canvas, prelude::*, px};
use jaal_engine::{Engine, NativeView, OverlayBlur, Placement};

pub(crate) fn trace_ai_off_target(target: &'static str) -> Option<impl gpui::IntoElement> {
    std::env::var_os("JAAL_UI_CHECK_AI_OFF")?;
    Some(
        canvas(
            move |bounds, window, _| {
                let center = bounds.center();
                let scale = window.scale_factor();
                crate::log(&format!(
                    "ui: {target} target {} {}",
                    (f32::from(center.x) * scale).round(),
                    (f32::from(center.y) * scale).round(),
                ));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
}

pub(crate) struct Hosted<V> {
    pub entity: Entity<V>,
    pub child: Option<(WindowHandle<V>, NativeView)>,
}

impl<V: 'static + Render> Hosted<V> {
    pub fn inline(entity: Entity<V>) -> Self {
        Self {
            entity,
            child: None,
        }
    }

    pub fn attached(handle: WindowHandle<V>, view: NativeView, cx: &App) -> Option<Self> {
        Some(Self {
            entity: handle.entity(cx).ok()?,
            child: Some((handle, view)),
        })
    }

    pub fn close(self, engine: Engine, browser: jaal_engine::Window, cx: &mut App) {
        if let Some((handle, view)) = self.child {
            let _ = engine.detach_view(browser, view);
            // A close action can run inside the child's own window update.
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        }
    }
}

#[cfg(any(target_os = "windows", feature = "mock"))]
pub(crate) fn enabled(args: &[String]) -> bool {
    cfg!(target_os = "windows")
        && (args.iter().take_while(|arg| *arg != "--").any(|arg| {
            matches!(
                arg.as_str(),
                "--jaal-overlays=gpui" | "--jaal-overlays-in-gpui"
            )
        }) || std::env::var("JAAL_UI_OVERLAYS").as_deref() == Ok("gpui"))
}

pub(crate) fn attach_sidebar_child(engine: Engine, browser: jaal_engine::Window, view: NativeView) {
    let placement = Placement {
        left: Some(0),
        top: Some(0),
        bottom: Some(0),
        width: Some(crate::theme::SIDEBAR_WIDTH),
        ..Placement::default()
    };
    engine
        .attach_view(browser, view, jaal_engine::ViewOptions::opaque(placement))
        .expect("attach the sidebar");
}

/// Chromium consults GPUI hit regions for both clicks and wheel input on
/// overlay children. A dedicated sidebar still gets its own placement.
pub(crate) fn attach(
    engine: Engine,
    browser: jaal_engine::Window,
    window: &mut Window,
    shared: bool,
) -> bool {
    if !engine.supports_overlay() {
        crate::log("ui: shared overlay unavailable in this engine");
        return false;
    }
    let trace = std::env::var_os("JAAL_UI_LOG").is_some();
    if !window.enable_overlay_layout(move |regions, viewport, scale| {
        if trace {
            let edges = |bounds: gpui::Bounds<gpui::Pixels>| {
                [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]
                    .map(|edge| (f32::from(edge) * scale).round() as i32)
            };
            let layout: Vec<_> = regions
                .iter()
                .map(|region| (region.name, edges(region.bounds)))
                .collect();
            crate::log(&format!(
                "ui: overlay geometry {}",
                serde_json::to_string(&layout).unwrap_or_default()
            ));
        }
        // Only the full-client overlay supplies Chromium backdrop coordinates.
        if !shared {
            return;
        }
        let filters: Vec<_> = regions
            .iter()
            .filter(|region| {
                region.blur > 0.
                    && region.bounds.size.width > px(0.)
                    && region.bounds.size.height > px(0.)
                    && region.clip.size.width > px(0.)
                    && region.clip.size.height > px(0.)
            })
            .map(|region| OverlayBlur {
                x: region.bounds.left().into(),
                y: region.bounds.top().into(),
                width: region.bounds.size.width.into(),
                height: region.bounds.size.height.into(),
                clip_x: region.clip.left().into(),
                clip_y: region.clip.top().into(),
                clip_width: region.clip.size.width.into(),
                clip_height: region.clip.size.height.into(),
                radius: region.radius.into(),
                sigma: region.blur,
            })
            .collect();
        let pixels = |size: gpui::Pixels| (f32::from(size) * scale).round() as u32;
        if let Err(error) = engine.set_overlay_blurs(
            browser,
            pixels(viewport.width),
            pixels(viewport.height),
            scale,
            &filters,
        ) && error != jaal_engine::Error::Gone
        {
            crate::log(&format!("ui: overlay backdrop: {error}"));
        }
    }) {
        crate::log("ui: shared overlay requires DirectComposition");
        return false;
    }
    if let Err(error) = engine.attach_overlay(browser, crate::native_view(window)) {
        window.disable_overlay_layout();
        crate::log(&format!("ui: could not attach shared overlay: {error}"));
        return false;
    }
    if shared {
        crate::log("ui: shared overlay attached");
    }
    true
}

/// Measures a body's resolved layout, including its current animation offset.
/// Use this inside the body so a shadow or a positioning wrapper owns no input.
pub(crate) fn body(name: &'static str, radius: f32, blur: f32) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            window.register_overlay_region(name, bounds, px(radius), blur, true)
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

pub(crate) fn dismiss_area() -> impl IntoElement {
    canvas(
        |bounds, window, _| window.register_overlay_region("dismiss", bounds, px(0.), 0., false),
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Resolve the placement used by a dedicated child in client coordinates.
/// Keep centering and edge constraints identical in both hosts.
pub(crate) fn place(window: &Window, placement: Placement) -> gpui::Div {
    fn axis(start: Option<i32>, end: Option<i32>, size: Option<i32>, extent: i32) -> (i32, i32) {
        let length = size.unwrap_or(extent - start.unwrap_or(0) - end.unwrap_or(0));
        let origin = match (start, end, size) {
            (Some(start), Some(end), Some(_)) => start + (extent - start - end - length) / 2,
            (Some(start), _, _) => start,
            (None, Some(end), _) => extent - end - length,
            (None, None, _) => (extent - length) / 2,
        };
        (origin, length.max(0))
    }
    let viewport = window.viewport_size();
    let (x, w) = axis(
        placement.left,
        placement.right,
        placement.width,
        f32::from(viewport.width).round() as i32,
    );
    let (y, h) = axis(
        placement.top,
        placement.bottom,
        placement.height,
        f32::from(viewport.height).round() as i32,
    );
    gpui::div()
        .absolute()
        .left(px(x as f32))
        .top(px(y as f32))
        .w(px(w as f32))
        .h(px(h as f32))
}
