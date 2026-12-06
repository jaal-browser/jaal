# Design

`lokha.html` is the look of jaal: the Calm design system, made on 2026-12-02 in its own design thread. Open it in a browser. The switches at the top pick the section, the window view, the space, light or dark, Mac or Windows, and the sidebar's side. A link can open one screen directly, for example `lokha.html#view=editor&os=win`. Its CSS variables are the color tokens; `crates/jaal-ui/src/theme.rs` and `look.rs` compute the same values.

`jaal.html` is the earlier design. It stays for its Settings screens, which `lokha.html` doesn't cover yet.

| Screen | What it shows |
|---|---|
| Window | The main window at rest, the command bar, split view, the sidebar hidden, the tab menu, site controls, downloads, find, a new space and a permission prompt |
| Settings | General, Spaces and AI. The other five entries in the settings menu are not designed |
| Components | Every control at real size, the tab row states, and the colors, type sizes and corner sizes |

The page is a mock, not app code. The names and values of its CSS variables are the color tokens the real UI should use.

## Decisions

Lokha, made on 2026-12-02:

- Calm is the default look: a frosted sidebar tinted by the space, in light and dark, over the blurred desktop.
- A space's icon is a planet in its accent hue (six kinds), an emoji, or an icon. Not a site's icon.
- A space's look is edited in one popover, after Arc's and Zen's theme pickers: a pad where up to three colors are dragged (left to right is the hue, top to bottom how strong), auto, light or dark for that space, presets with the galaxy first, a wavy slider for grain and a dial for how opaque the chrome is over the blurred desktop. The default is 50% opaque.
- The sidebar can sit on the left or the right, as a window setting.
- Pinned tabs live in folders. Each folder has a color; closed, it shows how many tabs it holds. Folders nest.
- The sidebar foot has the Library on the left, the spaces in the middle and a new space on the right.
- A media player shows above the foot while a tab plays sound.

The Library, decided 2026-12-02 in the Tab Management UX thread (prototype: `proposals/2026-12-02-library-interactive.html` there):

- The Library is its own page over the page area, not part of the sidebar, and the sidebar stays beside it. Its button replaces Downloads at the left of the foot.
- It holds the Journal (closed tabs grouped into tasks), Later (snoozed tabs), Saved and Downloads, with one search over them.
- No AI for now: a task's name, its grouping and "You stopped here" come from rules, and the user can rename a task.
- Snooze is in a tab's menu; a snoozed tab comes back by itself. Today tabs go to the Library on their own after a while (auto-archive).
- No Peek. The sidebar's favorites, spaces and pinned tabs stay as they are.

- Motion is "springy" (decided 2026-12-02 from `proposals/2026-12-02-motion.html`, option B over a quick ease-out): things that arrive overshoot a little and settle in about 320 ms (cubic-bezier(.34, 1.36, .5, 1)); menus and popovers pop in 260 ms with a little more bounce; things that leave speed up and go in 220 ms. Colors never overshoot: a space's colors fade in with an ease-out. With Windows' "Animation effects" off, nothing moves. The curves and times live in `crates/jaal-ui/src/motion.rs`. What moves:
  - the hidden sidebar slides out from the left edge and back;
  - switching space: the rows sweep in from the side of the new space's button, one after another, while the colors fade;
  - new tabs, pinned items, a folder's rows as it opens, and favorites arrive;
  - menus, the space editor, Downloads, the command bar and find pop in.
First run and the address bar, decided 2026-12-04:

- First run is its own small setup window before the browser opens, never a page inside it: option A of `proposals/2026-12-04-onboarding-a.html`, "the quiet column" (520 by 680, one choice per screen, a thin progress line). It has music and sound effects, off while jaal runs its background checks. Its colors are the icon's Clay and Ink; blue is out. The first space starts Clay. Import follows `../research/2026-12-04-browser-import.md`: the last-used browser profile comes over in one click, Arc and Zen spaces become jaal spaces, and passwords a browser locks (Chrome since app-bound encryption) come in through the CSV the user exports.
- The address bar is option B of `proposals/2026-12-04-address-bar-try.html`, "one ranked list": a big top hit with inline completion, a kind word on each row, search suggestions as one line of chips, `>` for commands, the space's sites as tiles when nothing is typed, and Ctrl+L lifting the tab's address into the same centered bar.

Made on 2026-11-09.

- The page floats as a card inside chrome tinted by the space's color. The address, favorites and spaces live in the sidebar. This beat a second direction with a spaces rail, a top address strip and an edge-to-edge page.
- A space sets two hues, one for the chrome and one for the accent. Every other color is computed from them, once for light and once for dark.
- A space shows as an icon, not a dot.
- On Windows the minimize, maximize and close buttons sit in the sidebar's top row, as in Zen. There is no strip above the page.
- Menus and popovers use the command bar's glass, one size down.

## Guesses, not decisions

- The tab menu's entries.
- The site panel follows Zen's, as asked on 2026-12-02, not the design's "site" view: its button sits at the address's right end, after the pinned extensions. The panel has four quick actions (copy link, pin, add to favorites, find), every extension as a tile (a click runs it; a right click pins it to the address or opens its page in chrome://extensions; a + opens the Web Store), and a Site section with a link to Chrome's settings for the site and how it is connected. The design's per-site permission toggles (Zen's Autoplay and Tracking rows) wait for the engine's site settings calls; until then, Site settings opens Chrome's page for the site.
- The site panel draws inside the sidebar's window, without blur, and the window reaches over the page while it is open. As a window of its own, it blanked the address field under it.
- Pinned extensions show as buttons at the right of the address, as in Zen. The design has no place for them yet.
- The rows in Settings, AI.
- Favicons are letter tiles that stand in for real site icons.
- The sidebar's menus open inside the sidebar, 8 DIPs from its edges, instead of hanging over the page. Windows blanks a child window wherever another child window covers it, even its see-through shadow, so a menu window over the sidebar hid the rows around it. Nothing blurs under these boxes: they use the glass color nearly opaque.
- The space editor is the design's 312 DIPs and hangs over the page's edge, with its icon picker beside it: while it is open the sidebar's window reaches over the page, as for the site panel, and is clear outside the sidebar. It has no Profile row yet: a space doesn't have its own profile yet. A new space's editor keeps the space when it closes (Enter in the name, or a click elsewhere); Escape takes a new space away again.
- The desktop shows through the chrome with Windows' own acrylic (the system backdrop for transient windows), spread over the whole window. The engine paints the space's look over it at the space's opacity: one color, two as a gradient, a third as a glow from the bottom left, or the galaxy's glows and stars, then the grain. The sidebar beside the page is clear, so the sidebar and the frame around the page are one surface. Slid out over the page, the sidebar carries the look's colors solid, since the page under it isn't blurred.
- Spaces made before Lokha keep their hue, how strong it was and their gradient's second hue, as one or two colors on the pad. Their line icons stay; new spaces take the planets first.
- Favorites are the design's big tiles, three to a row. A favorite that isn't open no longer shows faded; every tile looks the same until one is the active tab.
- Folders take the design's six colors (amber, blue, violet, green, coral, gray). A new folder takes the color after the last one made, and "Change color" in a folder's menu steps to the next; the design doesn't say how a color is picked. Folders saved before colors are blue. A closed folder shows how many pages it holds; an open one doesn't.
- The media player shows the newest tab that plays sound, with its icon, title and site, and pause and next buttons. Pausing goes through the page's media session, as the keyboard's media keys do. The player then stays with a play button until the tab closes or another tab plays. It says "Muted" when the tab is muted. A click on it shows the tab. The design's "Video · 41:12" line waits for the media session's metadata; the site stands in.
- Rows are the design's 34 DIPs, with 13.5 px titles, as asked on 2026-12-03.
- The Library's rules, for now: a closed Today tab is one task holding the pages it went through, in order. It is named after the first search in it (Google, Bing, DuckDuckGo, Brave, Kagi, Yahoo), else the page that was in front longest. "You stopped here" is the last page the tab showed; how far it was read waits for the engine to report scroll positions. Tasks don't merge, and pages can't be moved between tasks yet. The Journal keeps 90 days, except saved and waiting tasks.
- Snoozing, from a Today tab's menu: "Later ›" opens a second menu, after the user's reference (2026-12-03), with when each ends at the right: In 1 hour, In 3 hours, This evening (6:00 PM, until 17:00), Tomorrow (9:00 AM), This weekend (Saturday 9:00 AM, Monday to Thursday), Next week (Monday 9:00 AM) and Indefinitely, which waits in Later until it is opened. Picking a date and "when this page changes" wait. The tab closes into Later at once, and a toast says when it comes back, with Undo. From the third snooze of the same page the toast offers "Close it" instead, which takes it out of Later. Snoozing the last tab leaves a blank tab, so the window stays. A tab comes back at the top of its space's Today, loaded and not in front, with an accent mark until it is looked at; its space's button in the foot gets a dot. Anything that came due while jaal was closed comes back a few seconds after it starts. There is no notification.
- A Today tab no one has looked at for 12 hours goes to the Library, as in Arc; never the tab in front or one playing sound. A line at the top of Today ("3 tabs went to the Library · Review") opens the Journal. The clock counts from jaal's start, so a tab restored from the last session starts fresh.
- The Library page has no space filter and no Saved folders yet. Downloads in it list Chrome's recent downloads, with Show in folder and Cancel. When a download starts, the small downloads popover still opens above the foot, as Chrome's bubble does.
- Looking at a tab (from the sidebar, the command bar, Undo) closes the Library; so do Esc and the Library button.
- The sidebar's side is set from the sidebar button's right-click menu ("Put the sidebar on the right"); the design doesn't say where the setting lives. On the right, the page, the resize edge, sideways swipes, find, the space editor (its icon picker opens to its left) and the site panel follow it. On Windows the window buttons stay at the top right, which is now the sidebar's outer corner. The hidden sidebar slides in from the right edge.
- The tab menu lists Copy link, Pin in (space), Add to favorites, then Later ›, Move to space › and Move to folder › (when the space has folders) as second menus that open toward the page, then Mute tab (or Unmute) and Close tab. The sidebar's window reaches over the page while a second menu is open. A pinned item's menu has Move to space › and Move to folder › too. Right-clicking the sidebar's empty room gives New tab, New folder, New space, Edit space, which side the sidebar sits on, and Hide sidebar. Pinned tabs add Unpin and New folder; folders have Rename, New folder and Delete folder (which keeps the pages); a space's icon or name has Edit space, New folder, New space and Delete space. "Open in split view" waits for split view.
- With no favorites yet, the favorites grid takes no room. While a tab is dragged, a "Drop here to add a favorite" zone covers the address field, so nothing in the lists moves under the pointer.
- A pinned tab or favorite that isn't open shows its letter tile at 45% and its saved title. Clicking it opens its page; its cross closes the tab and keeps the item.
- Find's shadow is tighter than the design's popover shadow (4 px down and 12 px of blur, not 14 and 34). Find is its own window over the page, and the design's shadow would need about 60 DIPs of window around the bar, which would also take clicks meant for the page.
- Chrome's own prompts, in Chrome's look, hang below the address field: a site asking for notifications, the camera or the location, "Save password?", "Save address?" and "Save card?". The design's permission prompt (the Prompt view) is jaal's own look for the first of these; until it is built, Chrome's bubble stands in, so no prompt is lost.
- Hiding the sidebar: Ctrl+S, as in Arc, or the sidebar button the design puts before back. Ctrl+S is Chrome's "Save page as"; a page that takes Ctrl+S itself still gets it first. The sidebar slides back when the pointer touches the window's left edge (the 8 DIP frame) or when Ctrl+L needs the address field, and hides 350 ms after the pointer leaves it, unless a menu, the space editor, a rename, the address field or a drag is in use. It comes back over the page with a shadow, without the slide itself: motion isn't designed yet.
- Downloads open in the sidebar, like its menus: the popover is 220 DIPs wide, not the design's 308, and hangs above the foot. It opens by itself when a download starts, as Chrome's bubble does, and brings a hidden sidebar out. While something downloads, the button takes the accent with a thin bar under it. A finished file opens with a click on its row and has a folder button; a running one has a cancel button; a failed one that can resume has a retry button. A file Chrome holds as harmful shows "This file may be harmful" with Delete and Keep.
- The sidebar's right edge drags to make it wider, up to 480 DIPs, and a double click on the edge puts back the design's 236. It can't go narrower than 236, the width its menus, space editor and popovers are drawn for. The width is saved with the sidebar.
- The command bar's glass is clearer than the design's, as asked on 2026-12-02: 74% in light and 76% in dark.
- With nothing pinned, the space's pinned list takes no room, as in Arc and Zen. A tab dragged onto the space's name is pinned; while one is dragged, the name says "Drop to pin".
- Switching spaces without clicking, as asked on 2026-12-02: a sideways swipe over the sidebar (two fingers on a touchpad, or a tilted mouse wheel) moves one space each swipe, stopping at the ends; moving the fingers left brings the next space, as in Arc. A gesture's first 6 DIPs decide whether it is a swipe or a scroll, and it stays that until the fingers stop (crates/jaal-ui/src/swipe.rs); 30 DIPs sideways change space, and one gesture moves one space however far it goes (asked 2026-12-03): the inertia after the fingers lift belongs to it. Over the sidebar the mouse's back and forward buttons also move between spaces; over the page they go back and forward, as in Chrome.
- The window moves from the sidebar's empty places (the top row's gaps, the room under Today, the foot's gaps), as Arc's sidebar does, and from the strip of frame above the page, which is the only place left to grab with the sidebar hidden. The strip's top few pixels still resize the window. A double click on any of them maximizes the window or puts it back.
- Deleting a space closes its Today tabs and its pinned tabs, as in Arc. The last space can't be deleted.
- Setup (`crates/jaal-ui/src/onboarding/`): closing the setup window on a first run quits jaal without marking setup done, so it shows again next time; "Skip, I'll set it up later" is the way past it. From the command bar, "Set up jaal again" runs every step over the browser and "Import from another browser" runs only the import's screens; closing either keeps what was already imported.
- Setup shows each browser's own app icon, which Windows draws from the installed program (`shell:AppsFolder` for Arc). A browser that isn't installed, or whose icon hasn't loaded yet, gets a neutral tile with its initial, never a made-up logo. Setup's chips on "What comes over" and "Coming over" carry the same icons.
- Setup's keyboard, which the design doesn't cover: Tab and the arrow keys move between choices, Enter or Space picks the one with the keyboard, otherwise Enter is the screen's main button and Esc goes back. A click hands the keyboard back to the window.
- Importing from a browser again adds only what isn't there: an Arc or Zen space with the same name as a jaal space takes the pinned pages it lacks instead of becoming a second space. A browser that couldn't be read shows "jaal couldn't read Edge's things. Close Edge, then try again." with Try again and Import a file instead.
- Setup's sound is synthesized at run time from the design's Web Audio score (no files), at the design's 35% volume. The design's 3.4 s convolution reverb is a Freeverb, and its compressor a soft knee.
- The look step's theme becomes the first space's light, dark or auto; jaal has no window-wide theme setting.
- Until the engine can list Chrome's search engines and register jaal as a browser (ABI 1.13), the search step shows the design's seven engines and records the pick without applying it, and "Open Windows Settings" opens Settings › Default apps, where jaal isn't listed yet.
## Not designed yet

| Area | Missing |
|---|---|
| jaal's own pages | History and archive, the full downloads list, extensions and the Web Store install prompt |
| Settings | Search, Privacy, Extensions, Shortcuts, About |
| On the page | Right-click menu for links and pages, error pages (offline, crashed tab, bad certificate), site dialogs, link preview, picture-in-picture |
| Motion | Drag to reorder (rows don't make room yet) |
| Identity | App icon and wordmark |
| Later | AI panel, sync and sign-in |

## How it was made

Without the Critly skill, on purpose. A second thread designs jaal with Critly so the two can be compared.
