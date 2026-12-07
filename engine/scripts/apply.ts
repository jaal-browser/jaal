// `bun engine/scripts/apply.ts`: put jaal into the Chromium checkout.
//
// 1. Checks the tree is at chromium.lock's commit.
// 2. Restores the files touched by this series and the last applied series,
//    then applies patches/series in order.
// 3. Copies engine/src into the tree (//jaal), writing only files that
//    changed so the build doesn't recompile what it doesn't need to.
//
// Safe to run again after editing engine/src or a patch.

import { existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { heavyJob } from "./heavy";
import { ENGINE, checkTreeCommit, chromiumSrc, lock, ownFiles, patchedFiles, run, series } from "./lib";

const src = chromiumSrc();
checkTreeCommit(src);
await heavyJob("engine");

const patches = series();
const paths = [...new Set(patches.flatMap(patchedFiles).map(({ path }) => path))];
const manifest = run(["git", "rev-parse", "--path-format=absolute", "--git-path", "jaal-patch-paths"], src).out.trim();
const previous: string[] = existsSync(manifest) ? JSON.parse(readFileSync(manifest, "utf8")) : [];
const resetPaths = [...new Set([...previous, ...paths])];
const savePaths = (paths: string[]) => {
  const temporary = `${manifest}.${process.pid}.tmp`;
  writeFileSync(temporary, JSON.stringify(paths));
  renameSync(temporary, manifest);
};

// Keep both sets until the series succeeds so a later run can recover from a
// partially applied series, even if it comes from a different branch.
savePaths(resetPaths);
if (resetPaths.length > 0) {
  run(["git", "--literal-pathspecs", "checkout", lock().commit, "--", ...resetPaths], src);
}
for (const patch of patches) {
  run(["git", "apply", join(ENGINE, "patches", patch)], src);
  console.log(`applied          ${patch}`);
}
savePaths(paths);

const files = ownFiles(src);
let copied = 0;
for (const { from, to } of files) {
  const data = readFileSync(from);
  if (existsSync(to) && readFileSync(to).equals(data)) continue;
  mkdirSync(dirname(to), { recursive: true });
  writeFileSync(to, data);
  copied++;
}

// Remove files deleted from engine/src, so the tree matches it exactly.
const wanted = new Set(files.map((f) => relative(src, f.to)));
function prune(dir: string) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) prune(full);
    else if (!wanted.has(relative(src, full))) {
      rmSync(full);
      console.log(`removed ${relative(src, full)}`);
    }
  }
}
prune(join(src, "jaal"));
console.log(`//jaal: ${copied} of ${files.length} files updated`);
