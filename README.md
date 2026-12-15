# jaal

An Arc-style Chromium browser with Chrome extension support. The Windows build runs GPUI inside Chromium. The [Apple Silicon port](docs/engine-mac.md) is in progress.

## Development

Use Rust and Bun to check the workspace and build the Windows UI library.

```sh
bun run check
cargo build -p jaal-ui --release
```

See the [engine guide](docs/engine.md#running-the-browser-checks) for the Windows browser checks and the [current plan](docs/plan.md) for alpha scope.

### Run the mock on macOS or Windows

On an Apple Silicon Mac, run `bun run mac:doctor` first. The [Mac contributor guide](docs/engine-mac.md) starts with a standalone UI check that needs no Chromium checkout or paid runner.

Run `cargo run -p jaal-ui --features mock --bin jaal-mock` to open the UI with sample tabs. To start in setup, pass `-- --user-data-dir=target/profiles/mock-setup` with a fresh directory. Set `JAAL_UI_FAKE_IMPORT=1` for sample import data, `JAAL_UI_THEME=light` or `dark` to force a theme, and `JAAL_UI_SOUND=off` for a silent run.

Run `bun run test:mock` for the mock engine and GPUI checks.

jaal is licensed under [GPL-3.0](LICENSE).
