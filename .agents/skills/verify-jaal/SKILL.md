---
name: verify-jaal
description: Verify jaal browser changes in GPUI's mock or a real Chromium window on Windows, with an isolated profile.
---

# Verify jaal

Run commands from this checkout. Use `bun run check:changed` while editing and `bun run check` for the full code checks.

## Pick the browser

- **Mock.** Use for sidebar layout and GPUI interactions. Run `cargo run -p jaal-ui --features mock --bin jaal-mock -- --jaal-background`. The mock uses in-memory state by default. Use the real engine for storage, navigation, native windows, and release evidence.
- **Real.** Use PowerShell on Windows. After an engine change, build it first with `bun engine/scripts/build.ts` ([worktree-jaal](../worktree-jaal/SKILL.md)); UI-only changes skip that. Build the UI with `bun run ui`; it waits its turn in the heavy-job queue and runs at Idle priority. Run `bun engine/scripts/mirror-engine.ts` and set `$env:JAAL_ENGINE_OUT = (Resolve-Path target/engine-mirror).Path`. Read the line saying which engine it mirrored. Wait for 3 GiB available RAM before starting a browser check.

## Drive the change

Start with `bun engine/scripts/checks.ts --help` to see the check names. Run a single journey with `bun engine/scripts/checks.ts --only sidebar --jobs 1`, replacing `sidebar` with the affected journey. The runner creates a fresh profile under `target/profiles/`, launches behind the desktop, and writes logs under `target/profiles/check-runs/`.

| Journey | Visible result to check |
|---|---|
| Sidebar | Drag a Today tab to Pinned, rearrange it, and confirm the new order after restart. |
| Address bar | Press Ctrl+T, enter an address, and confirm the new tab shows the target page. |
| Library | Close a tab, open the Library, and reopen the tab from the Journal. |
| AI thread | Open a web page and press Ctrl+J. Check that Ask about this page is first and This tab is attached. Type a prompt and press Enter to see the recorded reply. Quit and reopen the same profile. Click the thread in Today and read the persisted reply. |

Run `bun engine/scripts/checks.ts --only ai-thread --jobs 1` for the recorded AI journey. It builds the sidecar and saves composer and thread screenshots in both themes under the run's profile directory. For live Codex, run `bun run build:ai` before mirroring the engine. The browser starts the sidecar at profile startup. The sidecar uses the existing `codex login` ChatGPT session.

For a visual change, exercise the same action and inspect the resulting real-browser screenshot. Use light and dark when the change uses theme colors. For a manual start use a new directory under `target/profiles/` with `--user-data-dir`, and record the PID. Close that browser before finishing. Keep the logs and screenshots.
