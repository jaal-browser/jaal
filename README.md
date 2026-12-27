# jaal

An AI browser, written in Rust on Chromium. It draws at 300 fps and uses 20% less memory than Chrome.

[![The jaal demo: an agent finds a cat-friendly hotel in Kyoto. Click to watch the 38-second video.](docs/brand/readme-demo.jpg)](https://kausthubh.dev/videos/jaal.mp4)

**Being built.** Early Windows builds run today and a Mac port is planned. [Join the waitlist](https://jaal-site.vercel.app) to hear when there's one to try.

- The sidebar, spaces and command bar are native, drawn with GPUI inside Chromium: [engine guide](docs/engine.md)
- Chrome extensions work, from the Chrome Web Store
- AI is optional, and the browser is complete without it

## Development

Use Rust and Bun to check the workspace and build the Windows UI library.

```sh
bun run check
cargo build -p jaal-ui --release
```

See the [engine guide](docs/engine.md#running-the-browser-checks) for the Windows browser checks and the [current plan](docs/plan.md) for alpha scope.

### Run the mock on macOS or Windows

Run `cargo run -p jaal-ui --features mock --bin jaal-mock` to open the UI with sample tabs. To start in setup, pass `-- --user-data-dir=target/profiles/mock-setup` with a fresh directory. Set `JAAL_UI_FAKE_IMPORT=1` for sample import data, `JAAL_UI_THEME=light` or `dark` to force a theme, and `JAAL_UI_SOUND=off` for a silent run.

Run `bun run test:mock` for the mock engine and GPUI checks.

jaal is licensed under [GPL-3.0](LICENSE).
