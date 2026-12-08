---
name: jaal-design
description: Rules, tokens and components for jaal's visible UI. Use before building or changing any screen, row, menu, page, animation or design mockup in crates/jaal-ui, and before merging one.
---

# Design jaal's UI

jaal should feel like Arc's sidebar, Linear's lists, Raycast's speed and Things' calm. **What good looks like is the browser drawing on the landing page**: [`landing-reference.jpg`](landing-reference.jpg), drawn from the same tokens in the jaal-site repo's `app/kit.css`. Judge every screenshot against it, side by side. Good design here is the default path: tokens in [`theme.rs`](../../../crates/jaal-ui/src/theme.rs), motion in [`motion.rs`](../../../crates/jaal-ui/src/motion.rs), components in [`ui.rs`](../../../crates/jaal-ui/src/ui.rs), and the Library ([`library_view.rs`](../../../crates/jaal-ui/src/library_view.rs)) as the worked example. Copy its structure for a new page.

## Steps

1. Write the view's job in one sentence and name its **one primary action**. If you can't, the view does two jobs: split it.
2. Build it from `ui.rs` components and theme tokens only. When no component fits, add one to `ui.rs`, built from tokens, rather than styling a one-off in the view.
3. Cover every state in the table below.
4. Run `cargo test -p jaal-ui --features mock --test design_tokens`. It fails on any raw color, font size or font weight outside theme.rs.
5. Take the screenshots in the checklist. Put each beside the nearest thing in the landing reference at the same scale, fix what looks worse, and shoot again until every box is ticked. Passing the rules below is not the bar: a grey slab on white passes them all.

## Rules

**One grid.** Everything lines up on a 4 px grid, and a view has one left edge for content. In the Library the bar, the section headers and every row's icon start 16 px in, and the search field's right edge meets the rows'. Rows put a 16 px icon slot first, always, so titles align even before an icon loads.

**The scales.** Use only these.

| Token | Values | Job |
|---|---|---|
| `text::CAPTION` `.caption()` | 12 / 16 | meta, times, hosts, section headers, counts |
| `text::BODY` `.body()` | 13.5 / 20 | rows, buttons, fields, menus (the sidebar's row size) |
| `text::TITLE` `.title()` | 16 / 22, strong | a panel's, dialog's or empty state's title |
| `text::DISPLAY` `.display()` | 22 / 28, strong | a page's one heading, if it needs one |
| `text::READING` `.reading()` | 15 / 24 | prose read top to bottom: a thread's answer. Never a list |
| `text::HEADING` `.heading()` | 24 / 32, weight 650 | the heading of a page of prose |
| weights | regular (the default), `MEDIUM` (`.medium()`), `STRONG` (`.strong()`) | strong for headings, section headers and the primary button; medium for a label that leads its line, such as a card's title |
| `space::S1` `S2` `S3` `S4` `S5` `S6` `S8` `S12` | 4 8 12 16 20 24 32 48 | every gap, padding and margin |
| `radius::SMALL/MEDIUM/LARGE` | 6 / 8 / 12 | chips / rows, buttons, fields, menu items / menus, panels |
| `size::ROW/CONTROL/CHIP/ICON` | 36 / 32 / 20 / 16 | row height / button, field, tab / chip / icon |

A box inside another takes the outer radius minus the padding: a `LARGE` menu with `S1` padding holds `MEDIUM` items.

**Colors from the theme only.** Text is `ink` (primary), `ink_2` (secondary), `ink_3` (meta, icons at rest), `ink_4` (disabled). Content sits on `surface`; an inset panel on `surface_2`. A selected row or tab in a list is `selected`. Hover is `fill_hover`. The **accent** is for one thing per view: the primary button, focus rings, a control that is on, and the one row that says what Enter will do (`accent_fill`, its mark in `accent`). A view with no accent pixel reads as grey; a view with two reads as noise. Links in running copy and banners stay in ink.

**Real favicons only.** Show a page with `favicons::render` (or `Favicons::render_page`, which also traces), passing `Favicons::image(url)`. A page with no saved icon borrows its site's: the origin's home page, any page on the same host, then the registrable domain. The neutral globe shows only when none of those has one. Never a letter tile, a colored square or a made-up logo. Files use `icons::FILE`.

One-color icons that would vanish on the row (GitHub's white mark in light mode) sit on a small `theme.icon_plate` tile; `favicons::render` decides by contrast, so don't add your own backgrounds behind icons. Screenshot every favicon list in both themes.

**One primary action per view.** One `Button::primary`. The rest are `secondary`, and quiet or rare ones (Forget, Show in folder) are `ghost`. Enter does the primary action.

**A row's actions live on the row.** No side panel of details. Give a `ListRow` its actions with `.action(ui::IconButton::new(id, icon, "Label", theme))`: they show at the row's right end, over the meta, on hover and while the row is selected, and each names itself in a tooltip. A click on the row does the main action (open, restore); Enter does it for the selected row and Delete removes it. A destructive one adds `.danger_on_hover(theme)`. More about a row (a task's pages) opens inline beneath it.

**Raised, not grey.** A control on the chrome or over a page is `ButtonKind::Raised`: white with a hairline shadow. One thing that needs a decision sits in a `ui::card`. `ButtonKind::Secondary` and `chip`, the `fill` slabs, are for forms and lists; quiet actions are plain words (`Ghost`).

**Hairlines are borders.** Draw a rule with `ui::hairline(theme)` or a `border_b_1()` on the box above it. A 1 px `div` covers two device pixels at 125%.

**Whitespace before borders.** Group with space first (more above a header than below it, `S4` vs `S1`), then a tone (`surface_2`), and a line only when both fail. Count the edges on screen: a box in a box, or two edges a few px apart, means one of them goes. No card around every row.

**Hierarchy by quieting.** Make the thing that matters win by turning the rest down (`ink_3`, caption) before making it louder. One line of meta beats two lines of chips.

**Every state.** Before merging, each applies or is ruled out in the PR:

| State | What it looks like |
|---|---|
| hover | `fill_hover`, instant (no transition) |
| pressed | the hover plus `.active` dimming, from the components |
| selected / current | `selected` fill, same weight as at rest so nothing shifts |
| keyboard focus | the accent ring on fields (`ui::search_field`), the selected row in lists; Up/Down move, Enter opens, Esc leaves |
| empty | `ui::EmptyState`: why it's empty, what goes here, at most one action |
| no results | `EmptyState` naming the query |
| loading | space held at its final size (icons keep their 16 px slot) |
| long text | titles truncate on one line; hosts give way first (`max 40%`) |
| narrow and wide | laptop 1366 and wide 1920, and the view's own narrow mode if it has one |
| light and dark | both, from the same tokens |

**Motion.** Every animation uses a `motion::Preset` by what is happening: `OPEN` (250 ms, a small spring) when something appears, `CLOSE` (150 ms, accelerating out) when it leaves, `SWITCH` (200 ms ease-out) when content replaces content, `REORDER` (250 ms spring) when a row moves, `TOGGLE` (200 ms) for a switch, `HOVER` (150 ms) for anything beyond a hover color. Move by 4 to 8 px and fade; never scale from zero, and keep opacity off the spring. Motion never delays input: keyboard focus moves before an animation starts, and an exit that still covers something clickable lasts at most 150 ms. `motion::duration` honors the system's reduced motion; use it (the presets do).

**Words.** Labels name things, buttons name actions ("Resume", "Show in folder"), sentence case everywhere, no "Click here", no exclamation marks.

## References and what to take

- **Arc's sidebar**: the calm: neutral fills, one raised active row, real favicons, generous row height. jaal's sidebar is the in-house reference for type and states.
- **Linear**: dense, scannable lists. One line per row, quiet meta on the right, keyboard first, the selection a neutral fill.
- **Raycast**: speed. Everything answers on the next frame, search is always one keystroke away, shortcuts are shown next to their command.
- **Things**: whitespace and restraint. Few sizes, headers that group by space, empty states that say something kind and useful.

Take how they work, not how they look: none of their colors, fonts or icons.

## Before-merge checklist

Put this in the PR with the screenshot paths, and tick only what you looked at:

- [ ] `bun run check` passes, including the `design_tokens` test.
- [ ] Light and dark screenshots of each changed view, at 1366 and 1920 wide, from the real browser. For the Library and sidebar: `bun engine/scripts/screens.ts --sections` (with `JAAL_ENGINE_OUT` set to your engine mirror) writes them to `target/screens/`.
- [ ] A motion capture of each new animation: the `*-open-strip.png` frame strip, or `ps("printseries", ...)` from `engine/scripts/accept.ts` for others.
- [ ] Squint at each screenshot: the view's one job leads, its groups read as groups.
- [ ] Every row, header and control starts on the view's grid; no near misses.
- [ ] Each screenshot sits beside the nearest part of `landing-reference.jpg` at the same scale in the PR, and doesn't look worse.
- [ ] No letter tiles, no raw colors, only the sizes and weights in the table.
- [ ] Every state in the table above is covered or ruled out.
- [ ] A reviewer who didn't build it looked at the screenshots before merge.
