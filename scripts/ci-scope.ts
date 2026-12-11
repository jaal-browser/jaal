// `bun scripts/ci-scope.ts [base]`: prints `rust=true` or `rust=false` for
// .github/workflows/checks.yml. A pull request that changes no Rust input
// skips the Rust toolchain, the Linux libraries, the Rust cache and every
// cargo step. With no base (a push to main) it always says true, so main
// still runs everything.

// Paths cargo reads, and the scripts and workflow that run it.
// - ai/: the AI tests load jaal-quickjs, and jaal-cli includes ai/browser-tools.json.
// - VERSION, engine/chromium.lock, the polish favicons, the demo's library page: include_str!/include_bytes!.
// - jaal.ico: launcher resource copied into Velopack's root stub.
// - package.json, bun.lock: the AI tests run only on the Rust path.
// ci-scope.test.ts fails when Rust starts reading a file outside these.
const RUST_INPUTS = [
  "crates/", "third_party/", "ai/", ".cargo/", "rust-toolchain",
  "Cargo.toml", "Cargo.lock", "clippy.toml", "rustfmt.toml",
  "VERSION", "engine/chromium.lock", "docs/design/proposals/2026-12-07-polish/fav/",
  "docs/design/2026-12-11/olin-icon.png", "docs/design/2026-12-11/olin-rooms.png",
  "docs/brand/icon/jaal.ico",
  "package.json", "bun.lock",
  "scripts/check.ts", "scripts/heavy.ts", "scripts/cargo-cache.ts", "scripts/ci-scope.ts",
  "engine/scripts/slot.ts", ".github/workflows/checks.yml",
];

/** The first changed path that needs the Rust checks, if any. */
export function rustInput(paths: string[]): string | undefined {
  return paths.find((path) => {
    const normalized = path.replaceAll("\\", "/");
    return RUST_INPUTS.some((input) => normalized === input || (input.endsWith("/") && normalized.startsWith(input)));
  });
}

if (import.meta.main) {
  const [base] = process.argv.slice(2);
  let reason = "a push runs everything";
  let rust = true;
  if (base) {
    const diff = Bun.spawnSync(["git", "diff", "--name-only", "--no-renames", "-z", base, "HEAD"]);
    if (diff.exitCode !== 0) throw new Error(`git diff ${base}: ${diff.stderr.toString().trim()}`);
    const input = rustInput(diff.stdout.toString().split("\0").filter(Boolean));
    rust = input !== undefined;
    reason = input ? `${input} changed` : "no Rust input changed";
  }
  console.error(`Rust checks: ${rust ? "on" : "off"} (${reason})`);
  console.log(`rust=${rust}`);
}
