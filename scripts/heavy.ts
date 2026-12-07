// `bun scripts/heavy.ts <command...>`: run a heavy command (a Rust build) in
// its turn in the machine-wide heavy-job queue (engine/scripts/slot.ts), at
// Idle priority with at most 4 Cargo jobs, sharing the machine's sccache.
// `bun run ui`, lint, test and dev-install.ts build this way.

import { setPriority } from "node:os";
import { holdHeavy } from "../engine/scripts/slot";
import { shareCargoCache } from "./cargo-cache";

const command = process.argv.slice(2);
if (!command.length) {
  console.error("usage: bun scripts/heavy.ts <command...>");
  process.exit(1);
}
if (command[0] === "cargo") {
  const cache = shareCargoCache();
  if (cache.wrote) console.log(cache.line);
}
await holdHeavy(command.join(" ").slice(0, 60));
// Children inherit the priority on Windows and the niceness elsewhere. A CI
// runner has the machine to itself.
const local = process.env.GITHUB_ACTIONS !== "true" && process.env.CI !== "true";
if (local) setPriority(19);
const child = Bun.spawn(command, {
  env: { ...process.env, ...(local && { CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? "4" }) },
  stdin: "inherit", stdout: "inherit", stderr: "inherit",
});
process.once("SIGINT", () => child.kill());
process.exitCode = await child.exited;
