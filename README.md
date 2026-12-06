# jaal

An Arc-style Chromium browser with Chrome extension support. The Windows build runs GPUI inside Chromium. The Apple Silicon port is planned.

## Development

Use Rust and Bun to check the workspace and build the Windows UI library.

```sh
bun run check
cargo build -p jaal-ui --release
```

See the [engine guide](docs/engine.md#running-the-browser-checks) for the Windows browser checks and the [current plan](docs/plan.md) for alpha scope.

jaal is licensed under [GPL-3.0](LICENSE).
