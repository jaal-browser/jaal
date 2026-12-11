//! The pieces a question is drawn from, shared by the thread page and the
//! cards that float over a page.

use super::*;
use crate::sidebar::FolderColor;

const PILL: f32 = 34.;
pub(super) const ACCOUNT: f32 = 48.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pill {
    /// The one answer that lets the agent go on.
    Main,
    Quiet,
}

pub(crate) fn pill(
    id: impl Into<SharedString>,
    label: &'static str,
    kind: Pill,
    theme: &Theme,
) -> gpui::Stateful<Div> {
    let main = kind == Pill::Main;
    let (hover, press) = (theme.fill_hover, theme.fill_press);
    div()
        .id(gpui::ElementId::Name(id.into()))
        .relative()
        .h(px(PILL))
        .flex_none()
        .px(px(space::S3 + 2.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::S2 - 1.))
        .rounded_full()
        .cursor_pointer()
        .body()
        .strong()
        .whitespace_nowrap()
        .map(|pill| {
            if main {
                pill.bg(theme.accent)
                    .text_color(theme.on_accent)
                    .hover(|pill| pill.opacity(0.92))
                    .active(|pill| pill.opacity(0.84))
            } else {
                pill.text_color(theme.ink_2)
                    .hover(move |pill| pill.bg(hover))
                    .active(move |pill| pill.bg(press))
            }
        })
        .when(label == "Take over", |pill| {
            pill.child(ui::icon(icons::HAND, theme.ink_2).size(px(size::ICON - 1.)))
        })
        .child(label)
}

/// A key on the main pill, in its own ink.
pub(super) fn key(keys: &'static str, theme: &Theme) -> Div {
    div()
        .h(px(size::CHIP - 2.))
        .mr(px(-5.))
        .px(px(space::S1 + 2.))
        .flex()
        .items_center()
        .rounded(px(radius::SMALL))
        .bg(gpui::Rgba {
            a: 0.18,
            ..theme.on_accent
        })
        .badge_text()
        .child(crate::shortcut_label(keys))
}

/// The page's own button, in the site's color when its icon has one, so the
/// user can find it on the page.
pub(super) fn site_button(label: String, icon: Option<&RenderImage>, theme: &Theme) -> Div {
    let (ground, ink) = icon
        .and_then(site_color)
        .unwrap_or((theme.ink, theme.surface));
    div()
        .h(px(size::CHIP + space::S1))
        .px(px(space::S2 + 1.))
        .flex()
        .items_center()
        .rounded(px(radius::SMALL))
        .bg(ground)
        .text_color(ink)
        .body()
        .strong()
        .max_w(px(260.))
        .child(div().truncate().child(label))
}

/// The strongest color in a site's icon, and the ink that reads on it. A
/// gray mark has none.
fn site_color(icon: &RenderImage) -> Option<(gpui::Rgba, gpui::Rgba)> {
    let pixels = icon.as_bytes(0)?;
    let (mut sum, mut weight) = ([0.; 3], 0.);
    let (mut solid, mut vivid) = (0_u32, 0_u32);
    for pixel in pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] > 127)
    {
        solid += 1;
        let rgb = [pixel[2], pixel[1], pixel[0]].map(|channel| f32::from(channel) / 255.);
        let most = rgb.iter().copied().fold(0., f32::max);
        let chroma = most - rgb.iter().copied().fold(1., f32::min);
        if chroma < 0.18 {
            continue;
        }
        vivid += 1;
        weight += chroma;
        for (total, channel) in sum.iter_mut().zip(rgb) {
            *total += channel * chroma;
        }
    }
    if vivid * 5 < solid || weight <= 0. {
        return None;
    }
    let [r, g, b] = sum.map(|total| total / weight);
    let (lightness, _, _) = crate::theme::to_oklch(r, g, b);
    let ink = if lightness > 0.72 {
        crate::theme::oklch(0.2, 0., 0., 1.)
    } else {
        crate::theme::oklch(1., 0., 0., 1.)
    };
    Some((gpui::Rgba { r, g, b, a: 1. }, ink))
}

pub(super) fn picture(
    picture: &Picture,
    (width, height): (f32, f32),
    who: &str,
    theme: &Theme,
) -> AnyElement {
    let pointer = picture.at.map(|(x, y)| {
        let white = crate::theme::oklch(1., 0., 0., 1.);
        div()
            .absolute()
            // The arrow's tip is 3 px into its 16 px drawing.
            .left(px((x * width - 3.).min(width - 56.)))
            .top(px((y * height - 3.).min(height - 34.)))
            .flex()
            .items_start()
            .child(
                div()
                    .relative()
                    .size(px(size::ICON + 2.))
                    .flex_none()
                    .child(
                        ui::icon(icons::POINTER, white)
                            .absolute()
                            .size(px(size::ICON + 4.))
                            .left(px(-1.5))
                            .top(px(-1.5)),
                    )
                    .child(
                        ui::icon(icons::POINTER, theme.accent)
                            .absolute()
                            .size(px(size::ICON + 1.)),
                    ),
            )
            .child(
                div()
                    .mt(px(space::S3))
                    .ml(px(-4.))
                    .px(px(space::S1 + 3.))
                    .py(px(2.))
                    .rounded(px(radius::LARGE))
                    .bg(theme.accent)
                    .text_color(theme.on_accent)
                    .badge_text()
                    .whitespace_nowrap()
                    .child(who.to_owned()),
            )
    });
    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .rounded(px(radius::LARGE))
        .overflow_hidden()
        .child(
            img(picture.image.clone())
                .size_full()
                .object_fit(gpui::ObjectFit::Cover)
                .rounded(px(radius::LARGE)),
        )
        .children(pointer)
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius::LARGE))
                .border_1()
                .border_color(theme.line_strong),
        )
        .into_any_element()
}

pub(super) fn accounts(pending: &PendingSignIn, theme: &Theme, choose: &Choose) -> AnyElement {
    let rows = pending.accounts.iter().enumerate().map(|(index, account)| {
        let on = index == pending.selected;
        let hover = theme.fill_hover;
        let choose = choose.clone();
        div()
            .id(SharedString::from(format!("ask-account-{index}")))
            .h(px(ACCOUNT))
            .flex_none()
            .px(px(space::S3))
            .flex()
            .items_center()
            .gap(px(space::S3))
            .rounded(px(radius::LARGE))
            .cursor_pointer()
            .map(|row| {
                if on {
                    row.bg(theme.accent_fill)
                } else {
                    row.hover(move |row| row.bg(hover))
                }
            })
            .child(avatar(&account.username, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().strong().child(account.username.clone()))
                    .when(!account.label.is_empty(), |words| {
                        words.child(
                            div()
                                .truncate()
                                .caption()
                                .text_color(theme.ink_3)
                                .child(account.label.clone()),
                        )
                    }),
            )
            .when(on, |row| {
                row.child(ui::icon(icons::CHECK, theme.accent_ink))
            })
            .on_click(move |_, window, cx| choose(Answer::Account(index), window, cx))
    });
    div()
        .id("ask-accounts")
        .mt(px(space::S3))
        // The rows' fill lines up with the words above, not their content.
        .mx(px(-space::S2))
        .max_h(px(ACCOUNT * 4.5))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .children(rows)
        .into_any_element()
}

/// The account's first letter on a color it keeps.
fn avatar(name: &str, theme: &Theme) -> Div {
    let letter = name.chars().next().unwrap_or('?').to_uppercase();
    let pick = name.bytes().map(usize::from).sum::<usize>() % FolderColor::ALL.len();
    div()
        .size(px(size::ICON + space::S3))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme.folder(FolderColor::ALL[pick]))
        .text_color(crate::theme::oklch(1., 0., 0., 1.))
        .caption()
        .strong()
        .child(letter.to_string())
}

pub(super) fn scopes(current: Scope, theme: &Theme, choose: &Choose) -> AnyElement {
    let options = Scope::ALL.into_iter().map(|scope| {
        let on = scope == current;
        let label = match scope {
            Scope::Once => "Once",
            Scope::Thread => "This thread",
            Scope::Site => "Always here",
        };
        let choose = choose.clone();
        let hover = theme.ink;
        div()
            .id(label)
            .h(px(size::CONTROL - 6.))
            .px(px(space::S3))
            .flex()
            .items_center()
            .rounded_full()
            .cursor_pointer()
            .caption()
            .map(|option| {
                if on {
                    option
                        .bg(theme.raised)
                        .shadow(theme.raised_shadow.clone())
                        .text_color(theme.ink)
                        .strong()
                } else {
                    option
                        .text_color(theme.ink_2)
                        .hover(move |option| option.text_color(hover))
                }
            })
            .child(label)
            .on_click(move |_, window, cx| choose(Answer::Scope(scope), window, cx))
    });
    div()
        .flex_none()
        .p(px(2.))
        .flex()
        .rounded_full()
        .bg(theme.fill)
        .children(options)
        .into_any_element()
}

/// What a command or tool would run, whole: a long one scrolls.
pub(super) fn command(id: &str, detail: &str, theme: &Theme) -> AnyElement {
    div()
        .id(SharedString::from(format!("{id}-detail")))
        .mt(px(space::S3))
        .max_h(px(160.))
        .overflow_y_scroll()
        .px(px(space::S3))
        .py(px(space::S2 + 2.))
        .rounded(px(radius::LARGE))
        .bg(theme.fill)
        .font_family(crate::theme::MONO)
        .caption()
        .line_height(px(18.))
        .text_color(theme.ink)
        .whitespace_normal()
        .child(detail.to_owned())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(color: [u8; 4]) -> Arc<RenderImage> {
        crate::favicons::render_image(image::RgbaImage::from_pixel(4, 4, image::Rgba(color)))
    }

    #[test]
    fn a_site_button_takes_the_icons_color_with_ink_that_reads_on_it() {
        let (ground, ink) = site_color(&icon([31, 92, 74, 255])).unwrap();
        assert!(ground.g > ground.r && ground.g > ground.b);
        assert!(ink.r > 0.9, "white on a dark green");
        let (_, ink) = site_color(&icon([255, 216, 20, 255])).unwrap();
        assert!(ink.r < 0.3, "dark on yellow");
        assert!(
            site_color(&icon([20, 20, 20, 255])).is_none(),
            "a gray mark"
        );
    }
}
