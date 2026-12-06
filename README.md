# jaal

An Arc-style browser on Chromium for Mac and Windows, with full Chrome extensions and optional AI.

The Windows browser runs GPUI inside jaal's Chromium engine. The Mac port follows the Windows milestones. See the [project plan](docs/plan.md) and [engine build instructions](docs/engine.md).

## Build

Use Rust and Bun to check the workspace and build the Windows UI library.

```sh
bun run check
cargo build -p jaal-ui --release
```

Run `bun engine/scripts/checks.ts` to test the built browser on Windows. See [Running the browser checks](docs/engine.md#running-the-browser-checks) for setup and options.

## License

jaal is licensed under GPL-3.0.
