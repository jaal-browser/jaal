// A clean clone can check its tools before downloading Rust dependencies or Chromium.
import { existsSync, statfsSync } from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, isAbsolute, join } from "node:path/posix";
import { chromiumSrc, lock } from "../engine/scripts/lib";

function output(...cmd: string[]) {
  if (!Bun.which(cmd[0])) return undefined;
  const result = Bun.spawnSync(cmd, { stderr: "pipe" });
  return result.exitCode === 0 ? result.stdout.toString().trim() : undefined;
}

function freeGiB(path: string) {
  while (!existsSync(path) && dirname(path) !== path) path = dirname(path);
  const disk = statfsSync(path);
  return Math.floor(disk.bavail * disk.bsize / 1024 ** 3);
}

const host = {
  platform: process.platform, arch: process.arch, output, freeGiB,
  exists: (path: string) => existsSync(path),
  gclient: () => Bun.which("gclient", {
    PATH: `${process.env.DEPOT_TOOLS ?? join(homedir(), "depot_tools")}:${process.env.PATH}`,
  }),
};

export function macChecks(src?: string, mac = host) {
  const issues: string[] = [];
  if (mac.platform !== "darwin" || mac.arch !== "arm64") {
    return [`Run this on Apple Silicon with native arm64 Bun. Detected ${mac.platform}/${mac.arch}.`];
  }
  if (!mac.output("rustc", "-vV")?.split("\n").includes("host: aarch64-apple-darwin")) {
    issues.push("Select an aarch64-apple-darwin Rust toolchain.");
  }
  if (!mac.output("cargo", "--version")) issues.push("Install Cargo with Rust.");
  const sdk = mac.output("xcrun", "--sdk", "macosx", "--show-sdk-version");
  if (!sdk) issues.push("Select an Xcode installation with a macOS SDK.");
  if (!src) return issues;

  // Match the Chromium SDK and fresh-checkout budget in engine-macos.yml.
  if (sdk && sdk !== "26.5") issues.push(`Chromium needs macOS SDK 26.5. Found ${sdk}.`);
  if (mac.output("xcrun", "metal", "--version") === undefined) issues.push("Install the Xcode Metal toolchain.");
  if (!mac.gclient()) issues.push("Add Chromium's depot_tools to PATH or set DEPOT_TOOLS.");
  if (!isAbsolute(src) || basename(src) !== "src") {
    issues.push("Set JAAL_CHROMIUM_SRC to an absolute path ending in /src.");
  } else if (mac.exists(join(src, ".git"))) {
    const head = mac.output("git", "-C", src, "rev-parse", "HEAD");
    if (head !== lock().commit) issues.push(`Expected Chromium ${lock().commit}. Found ${head || "no readable HEAD"}. Use a separate checkout.`);
  } else if (mac.exists(src) || mac.exists(join(dirname(src), ".gclient"))) {
    issues.push("Choose a fresh directory for jaal. Sync writes .gclient next to src.");
  } else {
    const free = mac.freeGiB(dirname(src));
    if (free < 120) issues.push(`A new Chromium checkout and build need 120 GiB free. Found ${free} GiB.`);
  }
  return issues;
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  if (args.length > 1 || (args.length && args[0] !== "--engine")) {
    console.log("Usage: bun run mac:doctor [--engine]");
    process.exit(args[0] === "--help" && args.length === 1 ? 0 : 2);
  }
  const src = args.length ? chromiumSrc() : undefined;
  const issues = macChecks(src);
  for (const message of issues) console.error(`fix  ${message}`);
  if (issues.length) process.exitCode = 1;
  else if (!src) console.log("ok  Mac UI prerequisites. Try the standalone mock in docs/engine-mac.md.");
  else if (existsSync(join(src, ".git"))) console.log(`ok  Chromium ${lock().version} at the pinned commit in ${src}. Dependencies and build still need verification.`);
  else console.log(`ok  Ready to sync Chromium ${lock().version} into ${src}. No checkout created.`);
}
