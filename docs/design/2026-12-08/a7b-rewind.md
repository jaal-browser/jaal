# A7b Rewind page, 2026-12-08

Library › Rewind: a day you can scrub, the moment under the playhead, search, and Restore. This builds on the Dec 7 proposal (`../proposals/2026-12-07-ai-v2/rewind.html`), PR #80's Library and its design system, and A7a's store (PR #101). Builders follow it as written. Sizes are DIPs. Colors are `Theme` fields from `crates/jaal-ui/src/theme.rs` as PR #80 leaves them, plus the tokens under "New tokens".

Mockup: [a7b-rewind.html](a7b-rewind.html), with `?state=`, `?theme=dark` and `?w=1920`. Regenerate the PNGs with `bun docs/design/2026-12-08/a7b-rewind/shots.ts`, which uses Playwright's headless shell and opens no window.

| State | Light 1366 | Dark 1366 | Light 1920 | Dark 1920 |
|---|---|---|---|---|
| Scrubbing a day | [png](a7b-rewind/shots/day-light-1366.png) | [png](a7b-rewind/shots/day-dark-1366.png) | [png](a7b-rewind/shots/day-light-1920.png) | [png](a7b-rewind/shots/day-dark-1920.png) |
| A week | [png](a7b-rewind/shots/week-light-1366.png) | [png](a7b-rewind/shots/week-dark-1366.png) | [png](a7b-rewind/shots/week-light-1920.png) | [png](a7b-rewind/shots/week-dark-1920.png) |
| Searching Rewind | [png](a7b-rewind/shots/search-light-1366.png) | [png](a7b-rewind/shots/search-dark-1366.png) | [png](a7b-rewind/shots/search-light-1920.png) | [png](a7b-rewind/shots/search-dark-1920.png) |
| Restore: confirm | [png](a7b-rewind/shots/restore-light-1366.png) | [png](a7b-rewind/shots/restore-dark-1366.png) | [png](a7b-rewind/shots/restore-light-1920.png) | [png](a7b-rewind/shots/restore-dark-1920.png) |
| Restored | [png](a7b-rewind/shots/restored-light-1366.png) | [png](a7b-rewind/shots/restored-dark-1366.png) | [png](a7b-rewind/shots/restored-light-1920.png) | [png](a7b-rewind/shots/restored-dark-1920.png) |
| The first day | [png](a7b-rewind/shots/first-light-1366.png) | [png](a7b-rewind/shots/first-dark-1366.png) | [png](a7b-rewind/shots/first-light-1920.png) | [png](a7b-rewind/shots/first-dark-1920.png) |
| Paused | [png](a7b-rewind/shots/paused-light-1366.png) | [png](a7b-rewind/shots/paused-dark-1366.png) | [png](a7b-rewind/shots/paused-light-1920.png) | [png](a7b-rewind/shots/paused-dark-1920.png) |
| With AI off | [png](a7b-rewind/shots/aioff-light-1366.png) | [png](a7b-rewind/shots/aioff-dark-1366.png) | [png](a7b-rewind/shots/aioff-light-1920.png) | [png](a7b-rewind/shots/aioff-dark-1920.png) |
| Rewind off | [png](a7b-rewind/shots/off-light-1366.png) | [png](a7b-rewind/shots/off-dark-1366.png) | [png](a7b-rewind/shots/off-light-1920.png) | [png](a7b-rewind/shots/off-dark-1920.png) |

![Scrubbing a day, light, 1366](a7b-rewind/shots/day-light-1366.png)
![A week, dark, 1366](a7b-rewind/shots/week-dark-1366.png)
![Restore, light, 1366](a7b-rewind/shots/restore-light-1366.png)

## The page's job

Show what you were doing at a moment, and get you back to it in one click. The one primary action is **Restore N tabs**.

Everything is GPUI, inside PR #80's `LibraryView`, as a `render_rewind` that replaces today's "Rewind is coming" empty state. Nothing is drawn by the engine. The Rewind nav item loses its "Soon" chip.

## Layout

The Library is the page area beside the sidebar: 1122 × 752 in a 1366 × 768 window, 1676 × 1064 at 1920 × 1080. PR #80's bar stays as it is: 16 in, 16 from the top, 8 below, the sections on the left and the search field on the right at a third of the width, clamped to 280 to 400.

Below the bar, the day view has two parts: the **stage** (the moment) and the **timeline** at the bottom. Both use the Library's 16 left and right edge.

### The stage

- 8 below the bar. The capture card on the left, then a 32 gap, then the moment panel. The panel is 360 wide when the window is under 1600, 400 from 1600.
- **Capture card.** Width is what is left: 698 at 1366, 1212 at 1920. Height keeps the page's aspect at capture time (`LW / LH` for the window that took it), so 468 and 769. Radius 12 (`radius::LARGE`), the page card's shadow, no other edge. The image fills it. Until the WebP decodes, the card is `surface_2` at its final size.
- Below 820 Library width the capture card is hidden and the panel takes the whole width.

### The moment panel

Top to bottom, left-aligned on the panel's edge, which is also where the list's icons start:

| Part | Size | Tokens |
|---|---|---|
| Space and day | caption, an 8 dot in the space's tint | `ink_3`. "School · Tuesday, Dec 8". "Today" for today |
| Time | display 22/28, strong, tabular | `ink`. "3:40 PM" |
| Stretch name | 12 above, title 16/22 strong | `ink`. AI on: the small model's name. AI off: the rule name, with a 16 search icon in `ink_3` when the name is the search that started the stretch |
| Recap | 2 above, caption | `ink_2`. One line, ellipsis. AI on only |
| Span | 2 above, caption, tabular | `ink_3`. "3:09 – 4:21 PM · 1 h 12 min · 14 pages" |
| Buttons | 12 above, 32 tall | `Button::primary` "Restore 7 tabs", `Button::secondary` "Open page" |
| Tabs header | `ui::section_header` | "7 tabs open at 3:40 PM". It names the moment, never the day: no "Today" for a past day |
| Tab rows | `ui::ListRow`, 36 tall | One per tab in that space's Today at that moment, in sidebar order. The page in front is the selected row (`selected`) with its active time as meta ("12 min"). Others show title and host |
| Thread header | `ui::section_header` with 4 above instead of 16 | "Thread", or "Threads" for more than one. AI on only, and only when a thread was open at that moment |
| Thread rows | `ListRow` with the 16 thread tile (`accent_fill`, `accent_ink`) | The thread's title, and "Not restored" as meta in `ink_3`. A click opens the thread wherever it is now, in Today or in Library › History |

**The count rule.** Restore counts and opens tabs only. The number on the button, in the tabs header and in the confirmation is always the number of tab rows under the tabs header. Threads sit in their own group under it and are never counted or restored: a thread still exists (in Today or in History), and putting it back would write to Today, which Restore never does.

**Overflow.** When the rows don't fit above the timeline, the list scrolls inside the panel and its bottom edge fades over 24 DIPs (the Scroll Fades rule). The time, stretch and buttons stay put.

Row actions (shown on hover and on the selected row, PR #80's rule): Open in new tab. A click on a row opens that page in a new tab at the top of the current space's Today.

### The timeline

- **Date row**, 32 tall, 16 above it: two 32 icon buttons (previous and next day; next is disabled on today), the date in body strong, the day's total and stretch count in caption `ink_3`, then the Day / Week segmented control (`fill` ground, 2 padding, 28 items, radius 6, the on item `raised` with `raised_shadow`). On the right: the status line, its button, and a 32 "More" icon button.
- **Status line**, caption `ink_3` with a 6 `ink_3` dot: "Recording on this device · 412 MB", then a ghost "Pause" button. Paused: a 14 pause icon and "Paused since 2:10 PM" in `ink_2`, then a secondary "Resume" button.
- **Track**, 8 below the date row plus 28 for the playhead's label: 44 tall, radius 12, `fill_hover`. It covers the hours from the day's first visit, rounded down, to its last, rounded up, and never less than 8 AM to 8 PM. Today runs to at least an hour past now.
- **Stretch blocks** inside it: inset 4, so 36 tall with radius 8 (12 minus 4). Padding 8, gap 6. Up to three 16 favicons, then the stretch name in caption `ink_2` when 88 or more is left for it; otherwise as many favicons as fit. The block under the playhead is `stretch_tint_on` with a 1 `stretch_edge` ring.
- **Visit ticks**, 6 under the track: one 1.5 × 8 mark per visit at its start, `visit_tick`.
- **Hours**, 6 under the ticks: caption `ink_3`, tabular, every 2 hours when an hour is under 90 wide, every hour above that. Labels closer than 16 to either end are dropped.
- **Playhead**: a 2 `accent` line with a 1 `surface` halo, from the label to the ticks. The label above the track: 24 tall, radius 6, padding 8, `menu` with `pop_shadow`, the time in caption strong `ink` and the stretch name in `ink_2`. It stays inside the track's ends.
- **Today**: after now, the track turns into a 1 dashed `line_strong` outline on `surface`. A 1.5 `ink_3` line marks now, with "Now" in caption `ink_3` beside its top.
- **Paused**: the paused span is a 36 band, radius 8, hatched with 1 lines of `line_strong` every 7 at 135°, with "Paused" in caption `ink_3` on a `surface` pill.

### Week

Day / Week switches the timeline. In Week the date row moves to the top of the body (8 below the bar) and reads "Dec 3 – 9", and the stage gives way to seven lanes, oldest at the top, today at the bottom.

- A lane is a row: radius 12, 8 padding, 8 apart. Its height shares what is left, up to 104 (72 at 1366, 104 at 1920). A 104 label column: the day ("Tue, Dec 8", "Today") in body, its total in caption `ink_3`. Then a 16 gap and the lane's track: the same blocks as the day track, `height − 16` tall up to 72.
- All lanes use one hour range, the union of the week's, so the same hour lines up down the page. One hours row sits 8 under the last lane.
- The day the playhead is on is the selected row (`selected`, its day in strong) and its track turns `surface`; the playhead is a plain 2 `accent` line on that lane.
- **Hover card** on a block, after 300 ms (instant when moving from block to block): `ui::menu` box, 288 wide, padding 12, 8 under the lane's track at the block's left edge. The stretch name in body strong, "Thu, Dec 3 · 1:12 – 4:48 PM · Dev" in caption `ink_3`, up to four favicons and "and 11 more pages", and a footer row "Click to open this moment" above a `line` rule. A click opens Day on that date with the playhead at the block's start.

### Search

Rewind reuses the Library's search field. While Rewind is the section, the field searches Rewind and its placeholder reads "Ask about anything you saw" (AI on) or "Search anything you saw" (AI off), as `docs/ai.md` section 9 says. `/` focuses it.

- The Rewind nav item stays selected while searching.
- Focused, the field has PR #80's 2 `accent` ring. With AI on it shows the keys "Ctrl ↵ Ask" before its clear button. Ctrl+Enter starts a thread (A7c). With AI off there is no hint and Ctrl+Enter does what Enter does.
- The moment panel becomes the results: a caption line "5 moments on 3 days" and "Newest first" in `ink_3`, then `section_header`s by day and one row per hit. A hit row: favicon, title, time as meta; under it, 2 apart and indented to the title, the excerpt in caption `ink_2` with the match on `accent_fill`, radius 3. 8 padding top and bottom.
- The capture card shows the selected hit's capture, with the excerpt in a strip over its bottom: 12 in from the card's edges, `menu` with `pop_shadow`, radius 8, a 16 text icon and the excerpt in caption with the match marked.
- The date row's summary reads "3 matches on this day". Each match on the day shown gets a 9 `ink` diamond with a 1.5 `surface` ring on the tick row. The playhead sits on the selected hit.
- No results: `ui::EmptyState` naming the query, in the panel's place.

### Restore

- **The confirmation.** "Restore N tabs" opens a popover 8 under the button, left edges aligned: `ui::menu` styling, 336 wide, padding 16. Title 16 strong "Restore 7 tabs". Body `ink_2`: "They open in a new folder in School, each where you left it. The tabs in your Today stay as they are." A 32 field with the folder icon in the space's folder color, holding the folder's name, focused and selected. Buttons: primary "Restore", ghost "Cancel". Footer on a `line` rule, caption `ink_3`: "Only the Wikipedia tab loads now. The rest load when you open them." Enter restores, Esc cancels.
- **The folder.** Named for the stretch ("TLBs and paging"; " 2" added if that name is taken). It goes at the top of the folders in the space the tabs were in. If that space no longer exists, the current space, and the body says so. The tabs keep their order. Threads are left out, as the count rule says.
- **The tabs.** The tab that was in front opens, loads, and scrolls to its saved position. The others are created unloaded and scroll when first opened.
- **After.** The Library closes, the window switches to that space, and the restored front tab is active. The folder row shows `accent_fill` for 600 ms, then fades over 1 s. The sidebar toast (`render_toast`, as on main) says "Restored 7 tabs from Tuesday, 3:40 PM" with Undo, which closes the folder's tabs and removes it. Today is never written.

### The first day, Rewind off, and the menu

- **First day.** Rewind is on and nothing is recorded yet. The stage holds `ui::EmptyState`: the 24 Rewind icon, "Rewind starts now", one paragraph, and two lines with 16 icons (where it's kept, what it never records). No action. The timeline shows today's empty track with the now marker. Previous day is disabled. The status line reads "Recording since 9:12 AM".
- **Rewind off.** `ui::EmptyState` with a third line about deleting, a primary "Turn on Rewind" and a ghost "Choose what to record". This is Rewind's own switch in the Library. It works with AI off.
- **More menu** (`ui::menu`): What's recorded…, Skip a site…, Delete this stretch, Delete this day, Delete a site…, then Turn off Rewind. "What's recorded" opens a panel listing the three layers (activity, page text, captures), each with its switch and size, and the folder path. Deletes take effect at once and show the sidebar toast with Undo for 6.5 s. The store deletes when the toast expires.

### With AI off

As `docs/ai.md` section 9 says: the timeline, search and Restore work. The search placeholder is "Search anything you saw" with no Ask hint. Stretches are named by rule. There is no recap line and no thread row. Nothing leaves a gap: the span line moves up under the name.

## Stretches and their names

A stretch is the run of visits in one space where no gap between one visit's end and the next one's start passes 10 minutes. A7b computes them when it reads a day; they aren't stored.

- **Rule name**, used with AI off and until A7c's name arrives: the query of the first visit in the stretch that is a search results page (Google, Bing, DuckDuckGo, or jaal's own composer search), in quotes. Otherwise the title of the visit with the most active time.
- **AI name and recap** come from A7c. A7b shows them when present.
- The block's favicons are its sites ordered by active time.

## Keyboard

The timeline has focus when Rewind opens, and the moment list's selected row is the front page.

| Key | Does |
|---|---|
| Ctrl+Shift+H | Opens Library › Rewind at now |
| Left, Right | Playhead to the previous or next visit's start |
| Shift+Left, Shift+Right | To the previous or next stretch's start |
| Page Up, Page Down | Previous or next day; in Week, previous or next week |
| Home, End | The day's first visit; End goes to now on today |
| Up, Down | Selects a row in the moment list (PR #80's rule) |
| Enter | Opens the selected row. With no row moved, that is the page you were on, as `docs/ai.md` has it |
| Shift+Enter | Restore: opens the confirmation. Enter in it restores |
| `/` | Focuses the search field. In it, Up and Down move through hits, Enter jumps the playhead to the hit and clears the search |
| Esc | In order: closes a popover or menu, clears the search, returns the playhead to now, closes the Library |

`docs/ai.md` says Esc returns to now. PR #80 has Esc close the Library. The order above keeps both.

The pointer: drag the playhead or press anywhere on the track to move it there, snapping to a visit's start within 6. The vertical wheel over the timeline steps one visit per notch. A horizontal trackpad scroll moves the playhead continuously.

## Motion

Scrubbing happens many times a minute, so it never animates.

| What | Duration | Easing |
|---|---|---|
| Playhead while dragging, and everything above it | none: the capture and the panel follow the playhead on the next frame | |
| Playhead on an arrow key | 120 ms glide, interruptible | ease-out |
| Day ↔ Week | `motion::SWITCH` (200 ms), the body rises 4 and fades in, as Library sections do | ease-out |
| Hover card, Restore popover open | `motion::OPEN`, from 4 above or below its anchor | spring, opacity off the spring |
| Popover close | `motion::CLOSE` (150 ms) | ease-in |
| A capture that wasn't cached | swaps in when decoded; no fade | |
| Library closing after Restore | `motion::CLOSE` | ease-in |
| New folder highlight | `accent_fill` held 600 ms, faded over 1 s | ease-out |

With reduced motion the glide and the rise go; fades stay at 100 ms or less.

## Speed

- Reading a day is one query on `visits_time` plus the checkpoints in range. Target: under 20 ms for a 300-visit day on this laptop, measured by A7a's fixture.
- Captures decode on a background thread into a cache of the 24 most recent (about 26 MB at 640 × 430 RGBA). When the playhead stops, the 5 visits on each side are decoded ahead.
- While dragging, the panel reads from the day already in memory: no query per frame.

## New tokens

The stretch tint uses the stretch's space's accent hue `sh`, so a block reads as its space in any window.

| Token | Light | Dark |
|---|---|---|
| `stretch_tint(sh)` | `oklch(0.62 0.13 sh / 0.15)` | `oklch(0.72 0.11 sh / 0.17)` |
| `stretch_tint_on(sh)` | same, alpha 0.28 | same, alpha 0.32 |
| `stretch_edge(sh)` | same, alpha 0.55 | same, alpha 0.6 |
| `visit_tick(sh)` | same, alpha 0.6 | same, alpha 0.6 |

These are functions on `Theme` taking a hue, next to `Theme::folder`. Nothing else is new: the playhead is `accent`, the match is `accent_fill`, the hatch is `line_strong`.

## What each element reads from the A7a store

| Element | Reads |
|---|---|
| Blocks, ticks, totals, stretch names | `visits` for the day by `started_at`: `started_at`, `ended_at`, `active_ms`, `space`, `site`, `url`, `title` |
| Favicons | `Favicons::image(url)` from the visit's URL, through `favicons::render` |
| The moment's tabs | the latest `checkpoints` row at or before the playhead, its `checkpoint_tabs` in `position` order, each moved forward to that tab's latest visit at or before the playhead (needs `visits.tab`, below) |
| The page in front | the visit whose `started_at` ≤ playhead < `ended_at` |
| "12 min" | that visit's `active_ms` |
| Capture | `visit_captures.webp` for that visit |
| Restore | each tab's visit `url`, `title`, `scroll_x`, `scroll_y` |
| Search | `visit_text` full-text match, joined to `visits` |
| Status line | the policy's `enabled`, `paused` and the store's size on disk |

## Store and engine additions

Named here; Sol builds them.

- **`visits.tab`**: a tab key that stays the same across navigations within a session. The recorder writes visits only for the front tab and checkpoints only every 15 minutes or after an open, so without it a moment can't follow a tab that navigated after its checkpoint.
- **A stable space id in `visits.space`** instead of the space's name. A renamed space would otherwise split its history, and the tint and Restore's destination need the space itself. The UI maps the id to the current name and look.
- **`checkpoint_tabs` thread rows**: a nullable `thread` column (or a sibling table) so a moment can list the threads in Today then. Optional for A7b; without it the moment lists no threads.
- **`Store::day(start, end)`**: the visits and checkpoints in a range, in one read.
- **`Store::capture(visit)`**: the WebP bytes, or none.
- **`Store::search(query, range, limit, offset)`**: hits with visit id, time, title, URL, space and a snippet whose matches are marked. Today's `snippet` call passes empty markers; use private-use characters and turn them into highlight runs in the UI.
- **Pause history**: `paused_since` in the recording policy for the status line, and a `pauses(start, end)` table so a past day can still show its hatched gap.
- **`enabled_at`** in the policy, for "Recording since 9:12 AM".
- **`Store::usage()`**: bytes on disk per layer, for the status line and "What's recorded".
- **Delete by stretch** is `Delete::TimeRange` on the stretch's span; by day the same. No new delete is needed.
- **Engine: an unloaded tab and a scroll restore.** Restore creates six tabs that don't load until opened, and each scrolls to its saved position on its first load. If the C API has no call that opens a tab without loading it, add one (for example a `deferred` flag on the open call), plus a one-shot scroll-to after load. Chromium's discarded-tab state is the likely base.

## Checks for the build

- On a fixture profile under `target/profiles/` with a scripted Tuesday, pressing keys to 3:40 PM shows the fixture page's capture and its seven tabs, in both themes, matching these PNGs.
- Restore creates one folder holding those seven URLs in that order, in the moment's space. Today's tab list is byte-for-byte the same before and after. Only the front tab has loaded. Undo removes the folder.
- Searching a phrase from the fixture text finds its visit, and Enter puts the playhead on it.
- Paused: no visits are written while paused, and the gap shows hatched afterwards.
- AI off (`check-ai-off`): the placeholder, rule names, and no thread rows or Ask hint.

## Change to A7a: captures are 960 px wide

Decided in review on 2026-12-08. A7a stores captures 640 px wide, and the card is 698 DIPs at 1366 and 1212 at 1920, so at 1920 the picture was upscaled 1.9× and its text couldn't be read. Captures are now **960 px wide WebP**. The 25 MB-a-day step-down becomes 960, then 640, then 480.

- **Sol re-measures.** `docs/ai.md` budgets about 35 KB a capture and 15 MB a day at 640 px, with 90 days or 2 GB kept. A 960 px capture has 2.25 times the pixels. A7a's three-day measurement runs again at 960 and reports the median capture size, the daily total and the days 2 GB then holds.
- **If 960 goes over the budget** (a typical day past 25 MB, or 2 GB holding fewer than 90 days), captures stay at 640, and the card is never drawn wider than the picture's own width in DIPs at the window's scale. The card is then centered in the space left of the panel, and the picture is never upscaled.

## Marking the match

`docs/ai.md` says results show the page "with the match marked". Marking the words on the picture needs their boxes at capture time, which A7a doesn't record. This design marks the match in an excerpt strip over the capture instead. Approved in review on 2026-12-08.
