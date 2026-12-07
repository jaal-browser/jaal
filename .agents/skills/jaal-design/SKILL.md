---
name: jaal-design
description: Design and review visible changes to jaal, including browser chrome, menus, Library, setup and their mockups.
---

# Design jaal's UI

1. Inspect the nearest existing screen in the browser or its mock. Use the sidebar as the reference for type, colors and interaction states. State the user's primary task in one sentence.
2. Align related controls and rows to one grid. Give each row a stable icon column, one clear title, and room for its useful secondary information. Group sections with spacing before adding borders or fills. Keep routine actions on the row or in its menu.
3. Use the platform font and semantic colors from [`theme.rs`](../../../crates/jaal-ui/src/theme.rs). Reuse the existing row, icon and input styles where they fit. Use accent for focus, the active choice or a primary action. Use a neutral surface for content that needs continuous reading.
4. For a page row, use Chromium's favicon for the page URL. Reserve the same icon space during loading. Use the existing neutral page glyph when there is no icon. Use file icons for local downloads.
5. Exercise the changed action with the mouse and keyboard. Review light and dark screenshots at the same size, plus one narrow width for panels that resize. Check title truncation, focus, menu edges, and empty and filtered results when they apply. Link the screenshots and state which checks ran in the PR. Use the browser for native focus, navigation and window behavior, and label any mock evidence as such.
