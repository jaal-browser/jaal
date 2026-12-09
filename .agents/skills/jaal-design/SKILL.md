---
name: jaal-design
description: How jaal looks and how a view gets there. Use before writing code that draws anything in crates/jaal-ui (a page, card, row, menu, animation), before a design mockup, and before merging either.
---

# Design jaal's UI

jaal looks like the browser drawn on its landing page: warm chrome with film grain, white pages set in it like cards, one clay accent, real site icons, the system face, generous room, and content that keeps its own colors. That drawing is the **quality bar**:

- [`docs/design/reference/landing-window.png`](../../../docs/design/reference/landing-window.png): the bar.
- [`docs/design/reference/thread-approval.html`](../../../docs/design/reference/thread-approval.html) and its `.png`: a jaal page drawn to the bar. Start a mockup from its `:root` tokens and structure.

Look at both images before you design anything. A view reaches the bar in an HTML **mockup** first, where a render takes a second, and then moves to GPUI with full **fidelity**.

## Steps

1. **Job.** Write the view's job in one sentence and name its one primary action. A view with two jobs becomes two views.
2. **Mockup.** Copy `thread-approval.html` to `docs/design/<date>/<view>.html` and draw the view in it, with every state in the table below that applies. Render each state and look at it:

   ```
   S=$(ls -d ~/AppData/Local/ms-playwright/chromium_headless_shell-*/chrome-headless-shell-win64/chrome-headless-shell.exe | tail -1)
   D=$(pwd -W)
   "$S" --hide-scrollbars --force-device-scale-factor=1 --allow-file-access-from-files --virtual-time-budget=2000 --window-size=1366,768 --screenshot="$D/shot.png" "file:///$D/docs/design/<date>/<view>.html"
   ```

   Put each render next to `landing-window.png`. Done when the two read as the same product and you'd show yours on the landing page; that takes at least two rounds. `docs/design/2026-12-08/a7b-rewind/shots.ts` renders many states, both themes and both widths in one run.
3. **Build** it in GPUI from the mockup: theme tokens in [`theme.rs`](../../../crates/jaal-ui/src/theme.rs), presets in [`motion.rs`](../../../crates/jaal-ui/src/motion.rs), components in [`ui.rs`](../../../crates/jaal-ui/src/ui.rs), and [`library_view.rs`](../../../crates/jaal-ui/src/library_view.rs) as the example page. When the mockup needs a size, weight or color the theme lacks, add a token named for its job to theme.rs, in the same change as its first use. When a part repeats, make it a component in ui.rs.
4. **Fidelity.** Screenshot the real browser at the mockup's size (`bun engine/scripts/screens.ts`, or `ps("printseries", ...)` from `engine/scripts/accept.ts`) and set it beside the mockup render:

   ```
   python -c "import sys;from PIL import Image as I;a,b=I.open(sys.argv[1]),I.open(sys.argv[2]);c=I.new('RGB',(a.width+b.width,max(a.height,b.height)),'white');c.paste(a);c.paste(b,(a.width,0));c.save(sys.argv[3])" mockup.png build.png pair.png
   ```

   Go region by region and list every difference: spacing, alignment, type size and weight, color role, icon, shadow, radius, a missing state. Fix each one. If GPUI can't draw something, write it in the PR with the closest result. Done when the list is empty. Compare color **roles**, not hues: the mockup draws the reference look (`--h: 75`, `--ha: 42`), while the build takes the space's look.
5. **Check.** `cargo test -p jaal-ui --features mock --test design_tokens` passes, then finish the checklist at the end.

## Materials

**Chrome** is the space's look (look.rs): its color painted with grain over the blurred desktop. The page sits in it as a white card (`PAGE_RADIUS` 10, `PAGE_FRAME` 8). The sidebar's active tab is the one raised white row.

**The accent** is the space's one color; in the reference look it is clay. It marks the view's primary action, keyboard focus, a control that is on, and the view's focal point when that point needs you (an approval waiting).

**Status** reads at a glance from a colored dot, node or short label: needs you in the accent, working in ink with motion, done in green, failed in red. Take each from a theme token, adding the token on first use.

**Content keeps its colors.** Real favicons through `favicons::render` (or `Favicons::render_page`), which falls back to the site's home page, the host, then the registrable domain, and draws the neutral globe when none has an icon; it also decides when a one-color icon needs `theme.icon_plate`. Files use `icons::FILE`. A site's own UI shown inside jaal keeps the site's colors (GitHub's green "Submit new issue"), and labels keep theirs. The chrome around content stays neutral, so the content carries the color.

**Type** is Segoe UI Variable, through `TypeScale` (`.caption()`, `.body()`, `.title()`, `.display()`, `.strong()`). Body (13.5 / 20) is the size of rows, buttons, fields and menus. Each level is a clear step from the next: a card's title 16 (`.title()`), a page's name 22 (`.display()`, "Library"), meta 12. A page that reads as a document, such as a thread under its question, opens with a larger heading (the reference uses 30 / 38; add the token with the first page that uses it). Semibold for headings, the selected thread and the primary button; medium for one emphasized word in a line.

**Space and shape** sit on a 4 px grid (`space::S1` to `S12`). A view has one left edge for content, and rows put a 16 px icon slot first so titles align before icons load. Rows are 36, controls 32, chips 20, icons 16 (`size::`). Radii are 6 / 8 / 12 (`radius::`); a box inside another takes the outer radius minus the padding between them.

**Depth** comes from the theme's shadows: `raised` for the active tab, the card shadow for pages, `pop_shadow` for boxes over the page, `glass_shadow` for menus and the command bar.

**The spool** marks AI and threads.

**Motion** uses a `motion::Preset` by what is happening: `OPEN` (250 ms, a small spring) when something appears, `CLOSE` (150 ms, accelerating out) when it leaves, `SWITCH` (200 ms ease-out) when content replaces content, `REORDER` (250 ms spring) when a row moves, `TOGGLE` (200 ms) for a switch, `HOVER` (150 ms) for anything beyond a hover color. Things move 4 to 8 px and fade, with opacity outside the spring. Keyboard focus moves before an animation starts, and an exit over something clickable lasts at most 150 ms. The presets honor the system's reduced motion.

## Composition

**One focal point.** Each view has one thing that matters most, and it may be bold: the approval card in the reference is the one clay object on the page. Everything else steps back to `ink_2` or `ink_3` and caption size.

**Grouping** comes from space first (more above a header than below it, `S4` against `S1`), then a tone (`surface_2`), then a hairline (`line`). Each boundary gets one edge.

**Actions.** One `Button::primary` per view, and Enter does it. The rest are `secondary`, with rare or quiet ones (Forget, Show in folder) as `ghost`. A row's actions live on the row: `ListRow::action(ui::IconButton::new(id, icon, "Label", theme))` shows them at the row's right end on hover and while selected, each named in a tooltip, with `.danger_on_hover(theme)` for a destructive one. A click on the row does its main action, Enter does it for the selected row, Delete removes it. More about a row opens inline beneath it.

**Words.** Labels name things and buttons name actions ("Resume", "Show in folder"), in sentence case and plain statements.

## States

Each applies or is ruled out in the PR:

| State | What it looks like |
|---|---|
| hover | `fill_hover`, instant |
| pressed | the hover plus `.active` dimming, from the components |
| selected / current | `selected` fill, same weight as at rest so nothing shifts |
| keyboard focus | the accent ring on fields (`ui::search_field`), the selected row in lists; Up/Down move, Enter opens, Esc leaves |
| empty | `ui::EmptyState`: why it's empty, what goes here, at most one action |
| no results | `EmptyState` naming the query |
| loading | space held at its final size (icons keep their 16 px slot) |
| long text | titles truncate on one line; hosts give way first (`max 40%`) |
| narrow and wide | laptop 1366 and wide 1920, and the view's own narrow mode if it has one |
| light and dark | both, from the same tokens |

## Before-merge checklist

Put this in the PR with the image paths, and tick only what you looked at:

- [ ] The mockup and its renders are in `docs/design/<date>/`, and they stand beside `landing-window.png`.
- [ ] The fidelity pair (mockup beside build) for each changed view, light and dark, 1366 and 1920, with its difference list worked to empty or each leftover explained.
- [ ] `bun run check` passes, including `design_tokens`.
- [ ] A motion capture of each new animation (the `*-open-strip.png` strip, or `ps("printseries", ...)`).
- [ ] Squinting at each screenshot, the view's focal point leads and its groups read as groups.
- [ ] Every row, header and control sits on the view's grid and left edge.
- [ ] Every page shows its real favicon, and every color, size and weight comes from theme.rs.
- [ ] Every state above is covered or ruled out.
- [ ] A reviewer who didn't build it compared the fidelity pairs before merge.
