---
name: verify-jaal
description: Verify jaal browser changes in GPUI's mock or a real Chromium window on Windows, with an isolated profile.
---

# Verify jaal

Run commands from this checkout. Use `bun run check:changed` while editing and `bun run check` for the full code checks.

For Apple Silicon preparation run `bun test scripts/mac-doctor.test.ts engine/scripts/build-settings.test.ts engine/scripts/compile-check.test.ts`. On a Mac, run `bun run mac:doctor` and follow the [standalone UI and native browser checks](../../../docs/engine-mac.md) separately. Record which ran and which still need a Mac.

## Pick the browser

- **Mock.** Use for sidebar layout and GPUI interactions. Run `cargo run -p jaal-ui --features mock --bin jaal-mock -- --jaal-background`. The mock uses in-memory state by default. Set `JAAL_UI_MOCK_PROFILE` to a folder under `target/profiles/` to load and save its `jaal-sidebar.json`, for example to seed favorites or a sidebar width before a screenshot. Use the real engine for storage, navigation, native windows, and release evidence.
- **Real.** Use PowerShell on Windows. After an engine change, build it first with `bun engine/scripts/build.ts` ([worktree-jaal](../worktree-jaal/SKILL.md)); UI-only changes skip that. Build the UI with `bun run ui`; it waits its turn in the heavy-job queue and runs at Idle priority. Run `bun engine/scripts/mirror-engine.ts` and set `$env:JAAL_ENGINE_OUT = (Resolve-Path target/engine-mirror).Path`. Read the line saying which engine it mirrored. Wait for 3 GiB available RAM before starting a browser check.

## Check a PR

Run a PR's browser checks on Depot, not on the laptop: push, then `bun scripts/pr-checks.ts --pr <n> --checks sidebar,favicons` (a suite, one check or a comma list). It waits for the run, saves logs and screenshots under `target/pr-checks/<n>/<run ID>/` and prints PASS, FLAKY or FAIL per check; exit 0 means all passed. Read the screenshots there for visual changes. Details: [Running the browser checks](../../../docs/engine.md#running-the-browser-checks). Use the local runs below only for quick iteration while editing.

## Drive the change

Start with `bun engine/scripts/checks.ts --help` to see the check names. Run a single journey with `bun engine/scripts/checks.ts --only sidebar --jobs 1`, replacing `sidebar` with the affected journey. The runner creates a fresh profile under `target/profiles/`, launches behind the desktop, and writes logs under `target/profiles/check-runs/`.

| Journey | Visible result to check |
|---|---|
| Sidebar | Drag a Today tab to Pinned, rearrange it, and confirm the new order after restart. |
| Sidebar drag | Reorder Today by dragging, Ctrl+click three tabs and make a folder from their menu, drag a tab into the folder, and scroll a long list under fixed favorites. Run `--only sidebar-drag`. |
| Address bar | Press Ctrl+T and type a question. Check that Tab switches to Ask, that editing there stops browser suggestions, and that Tab restores the edited text in Browser. Enter an address and confirm the new tab shows the target page. |
| Library | Close a tab, open the Library, and reopen the tab from the Journal. |
| Rewind | With Rewind on, visit a few pages, open Library › Rewind (Ctrl+Shift+H), scrub with Left and Right, and find a page by a word from its text. Run `--only rewind-page`; it saves the page in light and dark at three widths next to its profile. |
| AI thread | Open a web page and press Ctrl+J. Check that Ask opens with “This tab attached”. Type a prompt and press Enter to see the recorded reply. Quit and reopen the same profile. Click the thread in Today and read the persisted reply. |

Run `bun engine/scripts/checks.ts --only ai-thread --jobs 1` for the recorded AI journey. It builds the sidecar and saves composer and thread screenshots in both themes under the run's profile directory. For live Codex, run `bun run build:ai` before mirroring the engine. The browser starts the sidecar at profile startup. The sidecar uses the existing `codex login` ChatGPT session.

For the Windows taskbar, build the launcher with `bun scripts/heavy.ts cargo build --locked -p jaal-launcher --release`. Then run `bun engine/scripts/checks.ts --only taskbar --jobs 1` against the engine with the taskbar patch. The check launches the old pin's command in a disposable install and checks the profile it opens and the Shell properties of the browser, a popup and first-run setup.

For a visual change, exercise the same action and inspect the resulting real-browser screenshot. Use light and dark when the change uses theme colors. For a manual start use a new directory under `target/profiles/` with `--user-data-dir`, and record the PID. Close that browser before finishing. Keep the logs and screenshots.
