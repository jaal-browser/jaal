# A4c live view, 2026-12-08

What a person sees while a thread drives a tab: the agent bar, the cursor and highlight over the page, the sidebar status, Take over and Give back. This builds on the Dec 7 proposal (`../proposals/2026-12-07-ai-v2/live-view.html`) and the A4 approval hold. Builders follow it as written. Sizes are DIPs. Colors are `Theme` fields from `crates/jaal-ui/src/theme.rs`, plus the four new tokens below.

Mockup: [a4c-live-view.html](a4c-live-view.html), with `?state=`, `?theme=dark` and `?w=1920`. Regenerate the PNGs with `bun docs/design/2026-12-08/a4c-live-view/shots.ts`, which uses Playwright's headless shell and opens no window.

| State | Light 1366 | Dark 1366 | Light 1920 | Dark 1920 |
|---|---|---|---|---|
| Agent working | [png](a4c-live-view/shots/working-light-1366.png) | [png](a4c-live-view/shots/working-dark-1366.png) | [png](a4c-live-view/shots/working-light-1920.png) | [png](a4c-live-view/shots/working-dark-1920.png) |
| Waiting for approval | [png](a4c-live-view/shots/approval-light-1366.png) | [png](a4c-live-view/shots/approval-dark-1366.png) | [png](a4c-live-view/shots/approval-light-1920.png) | [png](a4c-live-view/shots/approval-dark-1920.png) |
| You took over | [png](a4c-live-view/shots/paused-light-1366.png) | [png](a4c-live-view/shots/paused-dark-1366.png) | [png](a4c-live-view/shots/paused-light-1920.png) | [png](a4c-live-view/shots/paused-dark-1920.png) |
| Give back: what changed | [png](a4c-live-view/shots/giveback-light-1366.png) | [png](a4c-live-view/shots/giveback-dark-1366.png) | [png](a4c-live-view/shots/giveback-light-1920.png) | [png](a4c-live-view/shots/giveback-dark-1920.png) |
| Finished | [png](a4c-live-view/shots/finished-light-1366.png) | [png](a4c-live-view/shots/finished-dark-1366.png) | [png](a4c-live-view/shots/finished-light-1920.png) | [png](a4c-live-view/shots/finished-dark-1920.png) |
| Failed | [png](a4c-live-view/shots/failed-light-1366.png) | [png](a4c-live-view/shots/failed-dark-1366.png) | [png](a4c-live-view/shots/failed-light-1920.png) | [png](a4c-live-view/shots/failed-dark-1920.png) |
| Tab in the background | [png](a4c-live-view/shots/background-light-1366.png) | [png](a4c-live-view/shots/background-dark-1366.png) | [png](a4c-live-view/shots/background-light-1920.png) | [png](a4c-live-view/shots/background-dark-1920.png) |

![Agent working, light, 1366](a4c-live-view/shots/working-light-1366.png)
![Waiting for approval, dark, 1366](a4c-live-view/shots/approval-dark-1366.png)
![Give back, light, 1366](a4c-live-view/shots/giveback-light-1366.png)

## Who draws what

| Element | Drawn by | Where | Covers page pixels |
|---|---|---|---|
| Agent bar | GPUI | the 40 DIP strip of chrome above the page | never |
| Lease edge | GPUI | the 8 DIP frame around the page, outside the page rect | never |
| Sidebar status | GPUI | sidebar | never |
| Approval card, change list | GPUI popover | over the page; in-window in shared overlay mode, an owned popup in the default mode, as menus do | yes, while open |
| Cursor, label, ripple, highlight | Chromium, a jaal layer | a layer above the leased tab's page | yes, click-through |

**The cursor and highlight are drawn by the engine, not GPUI.** This changes `docs/ai.md` ("GPUI draws the rest above the page"). The reasons:

- The engine sends the input and knows the element's box at that moment. Drawing there needs no round trip to GPUI, so the overlay can never delay an action, and the cursor lands in the same frame as the click.
- The layer composites with the page's own frames, so it can't lag a scroll or a resize by a frame, which an owned popup window would.
- It works the same in both Windows overlay modes. The default mode has no GPUI surface over the page, and an owned popup there needs the z-order checks against native prompts that `docs/ai.md` lists as a risk.
- Nothing enters the DOM, so a site still can't read, move or fake it.

The engine side is a `JaalAgentOverlay`: a `ui::Layer` stacked above the leased tab's `WebContents` layer, event-transparent, created on the first `browser_lease_set_overlay` call and destroyed with the lease. It paints only while its tab is the active tab of a visible window and no native modal is up (`JAAL_EVENT_NATIVE_MODAL`).

## The agent bar

- **Place.** Left and right edges match the page card. Top 8, height 32. While the bar shows, the page rect's top moves from 8 to 48 through `window_set_page_rect`: the page is 40 shorter and the bar covers none of it. Empty bar space drags the window, as the chrome does.
- **When it shows.** On the active tab while that tab's thread has a run holding or pausing a lease on it, and after the run until dismissed (see Finished). jaal resizes the page once when the bar appears and once when it goes. Switching to a driven tab shows the bar at the switch, in the same frame as the tab change.
- **Layout, left to right.** 2 inset, then gaps of 8:

| Part | Size | Tokens |
|---|---|---|
| Who chip | 20 square, radius 6, icon 13 | working `accent` / `on_accent`; waiting `wait`, icon ink `oklch(0.25 0.05 70)`; you `fill_press` / `ink`; done `accent_fill` / `accent_ink`; failed `danger_fill` / `danger` |
| Title | 13.5 semibold, max 260 then ellipsis | `ink`. The thread title, or "You're driving" when paused |
| Separator | 1 by 16 | `line_strong` |
| Step | 13.5 regular, ellipsis, 28 tall hit area, radius 7 | `ink_2`. A click opens the last five steps (Dec 7 proposal) |
| Step count | 12, tabular figures | `ink_3`. "Step 4". Finished shows "7 steps" |
| Chevron | 12 | `ink_3` |
| Buttons | 28 tall, radius 7, padding 12, icon 14, 13 semibold | primary `accent` / `on_accent`; secondary `fill` / `ink`; ghost transparent / `ink_2` |

- **Buttons per state.**

| State | Who chip | Step text | Buttons |
|---|---|---|---|
| Working | thread | the step title from the thread | Take over, Stop (ghost) |
| Waiting for approval | shield | "Needs you: approve **Submit new issue**", the held button's text in `ink` semibold | Take over, Stop (ghost) |
| You took over | hand | "Sol paused before step 5", then a chip "N changes" | **Give back** (primary), Stop (ghost) |
| Finished | check | "Done · " and the site's confirmation from the receipt | Receipt (ghost), Open thread, close (28 square) |
| Failed | alert | "**Stopped at step 6**" in `danger`, then the site's words in `ink_2` | Open thread, close |

- **The change chip.** 22 tall, radius 11, 12 semibold, `fill`; `fill_press` while its list is open. Shows only when the count is above 0.
- **Finished and failed stay** until the person clicks or types in the page, switches tab, or presses close. The page then grows back in one step. Removing the bar on a timer would move the page under the person while they read it.
- **No retry on failure.** A failed submit may have half happened. The thread decides with the person.
- **Outside agents** (the `jaal` command) get the same bar. The label is the client's name and the who chip shows the client's icon.

## The overlay over the page

- **Lease edge.** 2 `accent` ring plus a 3 `accent_fill` halo outside it, radius 10 (`PAGE_RADIUS`), around the page rect, inside the 8 frame. Shown while working and waiting. Gone while paused, finished or failed.
- **Cursor.** A 20 arrow filled `accent` with a 1.4 white stroke and shadow `0 1 2 black 35%`. Its tip is at (3.5, 2.5) in the arrow's box and lands on the target point: just past the end of the text for a fill, and near the bottom right corner of a button for a click, so the label hangs below the control instead of over its text.
- **Label.** The model's short name ("Sol") or the outside client's name. Pill 20 tall, radius 10, padding 8, 12 semibold, `on_accent` on `accent`, at (13, 12) from the tip. A 1.5 halo (white 90% in light, black 55% in dark) keeps it apart from page lines under it.
- **Ripple on click.** A 26 circle, 1.5 `accent` stroke, centered on the tip.
- **Highlight.** The element's box grown by 3, radius 8, 2 `accent` ring plus 3 `accent_fill` halo. On a held submit it uses `wait` and `wait_fill` and stays until the approval resolves.
- Filled text appears at once. There is no fake typing.

## Approval card

- **Anchor.** Opens at the held button: above it, right edges aligned, 14 gap with a 14 tip pointing at the button's center. When there is no room above, it opens below. It stays inside the page rect, 8 in from its edges.
- **Box.** 388 wide, padding 16, radius 12, `surface` (dark: `oklch(0.24 0.01 h)`), `glass_shadow`.
- **Content, top to bottom.** A "Needs you" pill and "Sol wants to press **Submit new issue**" in 12 `ink_3`. The question in 15 semibold. Rows in a grid with an 84 label column, 12.5 on 18, labels `ink_3`: Site (lock icon), As, then the fields, then Who sees it. The request in plain mono, 11.5 `ink_3` on `fill_hover`, radius 8: "POST /jaal-browser/jaal/issues · 4 fields". Buttons: Approve once (primary), Take over, then Deny (`danger` text) and a 28 menu with "Don't ask on this site in this thread". A footer line in 12 `ink_3` above a `line` rule: "If the site, the account or what's sent changes, jaal asks again."
- **Whose words.** Site, As, the field rows and the request line come from the request the engine holds, and they are the record. The question and "Who sees it" are the agent's description of the action. Payment forms always ask, as A4 says.

## Give back

- The change chip opens a list, 440 wide, padding 12, radius 12, `menu`, `glass_shadow`, 8 below the chip. Heading "Since Sol paused, you changed" in 12 semibold `ink_3`. One row per change: a 14 pencil icon, the field's label in semibold, the old value struck through in `ink_3`, the new value in `ink` with the added part on `accent_fill`. A footer on `fill_hover`: "Sol gets this list and a fresh look at the page."
- Give back sends that list and a fresh snapshot to the agent and adds a "You changed" step to the thread. Scrolling, hovering and reading are not changes.
- Password and one-time-code fields show "changed" with no values, in the list and to the agent.

## Sidebar

- **Thread row** trailing status: a 14 spinner (`line_strong` track, `accent` arc) while working; a "Needs you" pill (18 tall, radius 9, 11.5 semibold, `wait_ink` on `wait_fill`) while waiting; a 14 pause icon `ink_3` while paused; a 14 check `ink_3` when done; a 14 alert `danger` when failed.
- **Step line** under the thread row: 22 tall, 12, `ink_3` (`wait_ink` while waiting), one line with ellipsis. "Filling in the title · step 4", "Waiting for you to approve the submit", "Paused · you're driving", "Created issue #131", "Stopped · GitHub couldn't create the issue".
- **Tab mark** on the driven tab's favicon: an 8 dot at (-3, -3) from its bottom right, with a 1.5 ring in the row's own background. `accent` with a pulse while working, `wait` while waiting, `ink_4` while paused, nothing after the run.
- **Space dot.** A space with a waiting run gets the 7 `wait` dot on its space button, with a 1.5 `chrome_bottom` ring.
- A tab in the background draws no bar and no overlay. Its status lives only in the sidebar and the thread.

## New tokens

| Token | Light | Dark |
|---|---|---|
| `wait` | `oklch(0.75 0.15 75)` | `oklch(0.8 0.13 78)` |
| `wait_fill` | `wait` at 22% | `wait` at 20% |
| `wait_ink` | `oklch(0.47 0.11 65)` | `oklch(0.87 0.11 82)` |
| `danger_fill` | `danger` at 12% | `danger` at 18% |

`wait` has a fixed hue, so "Needs you" reads the same in every space. In a space whose accent is near amber, the icon, the word and the missing animation still tell waiting from working.

## Motion

| What | Duration | Easing |
|---|---|---|
| Bar content when the state changes | 120 ms crossfade | ease-out |
| Who chip color | 150 ms | ease-out |
| Edge in and out | 150 ms opacity | ease-out |
| Cursor glide to the next target | 200 ms, starting when the engine sends the input | `cubic-bezier(.2, .8, .2, 1)` |
| Cursor first appearance | 120 ms, opacity and scale 0.8 to 1 | ease-out |
| Ripple | 500 ms, scale 0.3 to 1.5, opacity 0.8 to 0 | ease-out |
| Highlight | shown 600 ms, then 200 ms fade | ease-out |
| Take over: edge, cursor and highlight leave | 100 ms | ease-out |
| Approval card and change list open, from the tip or chip | 160 ms, opacity and scale 0.96 to 1 | ease-out |
| Popovers close | 100 ms | ease-in |
| Tab mark pulse | 1.6 s loop, scale 1 to 2.4, opacity 0.7 to 0 | ease-out |
| Spinner | 800 ms per turn | linear |

The page resize when the bar comes or goes is not animated: resizing Chromium every frame costs a layout per frame. With reduced motion on, the cursor jumps, there is no ripple or pulse, and fades stay at 100 ms or less.

## Engine events and calls

Already there: `JAAL_EVENT_BROWSER_LEASE_PAUSED` and `_ENDED` (1.16), `JAAL_EVENT_BROWSER_APPROVAL`, `browser_lease_pause` and `browser_approval_resolve` (1.21, PR #102). A4c adds these on the first free C API minor after whatever is on main when the engine work starts. Other open PRs claim minors too, so this spec fixes no number. New `jaal_event` fields start past the previous struct's size, as the header asks.

| Name | Kind | Carries | The UI uses it for |
|---|---|---|---|
| `JAAL_EVENT_BROWSER_ACTION` | event | `tab`, `lease_epoch`, `action_kind` (click, fill, select, press, scroll, navigate), `action_phase` (dispatched, settled), `action_rect` (viewport DIPs, zero for press and navigate), `action_ok` | refreshing the thread's live card on settled; tests that compare the cursor and highlight to the element |
| `JAAL_EVENT_BROWSER_USER_EDIT` | event | `tab`, `lease_epoch`, `edit_count`: fields changed, navigations and submits since the pause, coalesced to one event per 100 ms | the "N changes" chip and the sidebar step line |
| `browser_lease_set_overlay(tab, epoch, const jaal_agent_overlay*)` | call | `struct_size`, ARGB `accent`, `on_accent`, `wait`, `wait_fill`, UTF-8 `label` up to 24 bytes, `dark`. Null hides the overlay | giving the engine the space's colors and the label. Called at lease start and when the theme or space look changes |
| `browser_lease_changes(tab, epoch, reply, user_data)` | call | JSON: `fields` (`label`, `before`, `after`, `sensitive`), `navigations` (URLs), `submits` (`method`, `url`) | the change list, and what Give back sends |
| `browser_lease_resume(tab, epoch, uint64_t* out_epoch)` | call | ends the pause and keeps the lease under a new epoch, so an action queued before the pause can't run | Give back |
| `JAAL_EVENT_BROWSER_APPROVAL` JSON | adds keys, no struct change | `submitter_rect` (viewport DIPs), `method`, `origin`, `path`, `fields` (`label`, `value`, `sensitive`) | anchoring the card and filling its rows |

**Take over** is the engine's existing pause: a mouse-down or a key-down in the page sends `JAAL_EVENT_BROWSER_LEASE_PAUSED` before the event reaches the page, and the running batch stops before its next action. Wheel, mouse moves and hovering never pause. The bar switches to "You're driving" in the frame that handles the event. The Take over button calls `browser_lease_pause`.

## Keyboard

- **Esc does not stop the agent.** Esc belongs to the page: it closes the site's dialogs and menus. Any key press in the page already takes over, which pauses the agent before its next action. Pausing is safe and undoable. Stop ends the turn and drops its plan, so it takes a deliberate click.
- **Ctrl+Shift+Enter** gives back while paused. It follows Ctrl+Enter, which sends in the composer. jaal's shortcut filter claims it, so the page never sees it.
- **F6** moves focus into the bar, as Chrome's toolbar does. Tab goes through the step, Take over or Give back, then Stop. Esc in the bar returns focus to the page without taking over.
- **Approval card.** It opens with focus on the card, not on a button, so Enter can't approve by accident. Tab reaches Approve once, Take over, Deny and the menu. Esc hides the card and leaves the request held. The bar still says "Needs you", and a click on its step reopens the card.
- **Change list.** Esc closes it.

## With AI off

Nothing renders. No bar, edge, cursor, highlight, card or sidebar status. The page rect never shrinks. Leases only come from AI, so no lease or action events arrive, and GPUI never calls `browser_lease_set_overlay`, so the engine never creates the overlay layer.

## Checks for the build

- In a real-browser screenshot on the A4 fixture form, both themes: the bar, cursor and highlight match these PNGs. The page rect's top is the bar's bottom plus 8, and no bar pixel is inside the page rect.
- A click in the page during a batch: `LEASE_PAUSED` arrives and no further action from that batch runs. Give back returns a change list with the field the test edited, and the agent continues under the new epoch.
- A background driven tab paints no overlay pixels. Switching to it shows the bar and cursor at the last target.
- AI off: the browser suite's screenshots match main.
