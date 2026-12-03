# Design

`jaal.html` is the look of jaal. Open it in a browser. The switches at the top change the screen, the space, the theme and the platform.

| Screen | What it shows |
|---|---|
| Window | The main window at rest, the command bar, split view, the sidebar hidden, the tab menu, site controls, downloads, find, a new space and a permission prompt |
| Settings | General, Spaces and AI. The other five entries in the settings menu are not designed |
| Components | Every control at real size, the tab row states, and the colors, type sizes and corner sizes |

The page is a mock, not app code. The names and values of its CSS variables are the color tokens the real UI should use.

## Decisions

- Motion is "springy" (decided 2026-12-02 from `proposals/2026-12-02-motion.html`, option B over a quick ease-out): things that arrive overshoot a little and settle in about 320 ms (cubic-bezier(.34, 1.36, .5, 1)); menus and popovers pop in 260 ms with a little more bounce; things that leave speed up and go in 220 ms. Colors never overshoot: a space's colors fade in with an ease-out. With Windows' "Animation effects" off, nothing moves. The curves and times live in `crates/jaal-ui/src/motion.rs`. What moves:
  - the hidden sidebar slides out from the left edge and back;
  - switching space: the rows sweep in from the side of the new space's button, one after another, while the colors fade;
  - new tabs, pinned items, a folder's rows as it opens, and favorites arrive;
  - menus, the space editor, Downloads, the command bar and find pop in.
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
- The sidebar's menus and the space editor open inside the sidebar, 8 DIPs from its edges, instead of hanging over the page. Windows blanks a child window wherever another child window covers it, even its see-through shadow, so a menu window over the sidebar hid the rows around it. The space editor is therefore 220 DIPs wide, not 272, and nothing blurs under these boxes: they use the glass color nearly opaque.
- The tab menu lists Copy link, Pin in (space), Add to favorites, a "Move to (space)" row for each other space, and Close tab. Pinned tabs add Unpin and New folder; folders have Rename, New folder and Delete folder (which keeps the pages); a space's icon or name has Edit space, New folder, New space and Delete space. "Open in split view" waits for split view.
- With no favorites yet, the favorites grid takes no room. While a tab is dragged, a "Drop here to add a favorite" zone covers the address field, so nothing in the lists moves under the pointer.
- A pinned tab or favorite that isn't open shows its letter tile at 45% and its saved title. Clicking it opens its page; its cross closes the tab and keeps the item.
- Find's shadow is tighter than the design's popover shadow (4 px down and 12 px of blur, not 14 and 34). Find is its own window over the page, and the design's shadow would need about 60 DIPs of window around the bar, which would also take clicks meant for the page.
- Chrome's own prompts, in Chrome's look, hang below the address field: a site asking for notifications, the camera or the location, "Save password?", "Save address?" and "Save card?". The design's permission prompt (the Prompt view) is jaal's own look for the first of these; until it is built, Chrome's bubble stands in, so no prompt is lost.
- Hiding the sidebar: Ctrl+S, as in Arc, or the sidebar button the design puts before back. Ctrl+S is Chrome's "Save page as"; a page that takes Ctrl+S itself still gets it first. The sidebar slides back when the pointer touches the window's left edge (the 8 DIP frame) or when Ctrl+L needs the address field, and hides 350 ms after the pointer leaves it, unless a menu, the space editor, a rename, the address field or a drag is in use. It comes back over the page with a shadow, without the slide itself: motion isn't designed yet.
- Downloads open in the sidebar, like its menus: the popover is 220 DIPs wide, not the design's 308, and hangs above the foot. It opens by itself when a download starts, as Chrome's bubble does, and brings a hidden sidebar out. While something downloads, the button takes the accent with a thin bar under it. A finished file opens with a click on its row and has a folder button; a running one has a cancel button; a failed one that can resume has a retry button. A file Chrome holds as harmful shows "This file may be harmful" with Delete and Keep.
- The sidebar's right edge drags to make it wider, up to 480 DIPs, and a double click on the edge puts back the design's 236. It can't go narrower than 236, the width its menus, space editor and popovers are drawn for. The width is saved with the sidebar.
- A space has more to pick from than the design's 12 icons and 8 colors, as asked on 2026-12-02: 36 icons, 16 colors, a gradient (none, or a second color the chrome fades to from top to bottom) and a strength (None, Soft, Medium, Vivid: how much color the chrome takes; Soft is the design's tint, None is grey). The command bar's glass is clearer: 74% in light, as the design has it, and 76% in dark.
- With nothing pinned, the space's pinned list takes no room, as in Arc and Zen. A tab dragged onto the space's name is pinned; while one is dragged, the name says "Drop to pin".
- Switching spaces without clicking, as asked on 2026-12-02: a sideways swipe over the sidebar (two fingers on a touchpad, or a tilted mouse wheel) moves one space each swipe, stopping at the ends; moving the fingers left brings the next space, as in Arc. Over the sidebar the mouse's back and forward buttons also move between spaces; over the page they go back and forward, as in Chrome.
- The window moves from the sidebar's empty places (the top row's gaps, the room under Today, the foot's gaps), as Arc's sidebar does, and from the strip of frame above the page, which is the only place left to grab with the sidebar hidden. The strip's top few pixels still resize the window. A double click on any of them maximizes the window or puts it back.
- Deleting a space closes its Today tabs and its pinned tabs, as in Arc. The last space can't be deleted.

## Not designed yet

| Area | Missing |
|---|---|
| First run | Import from Chrome or Arc, set as default browser, make the first space |
| jaal's own pages | History and archive, the full downloads list, extensions and the Web Store install prompt |
| Settings | Search, Privacy, Extensions, Shortcuts, About |
| On the page | Right-click menu for links and pages, error pages (offline, crashed tab, bad certificate), site dialogs, link preview, picture-in-picture |
| Motion | Drag to reorder (rows don't make room yet) |
| Identity | App icon and wordmark |
| Later | AI panel, sync and sign-in |

## How it was made

Without the Critly skill, on purpose. A second thread designs jaal with Critly so the two can be compared.
