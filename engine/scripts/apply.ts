// `bun engine/scripts/apply.ts`: put jaal into the Chromium checkout.
//
// 1. Checks the tree is at chromium.lock's commit.
// 2. Applies patches/series in order to clean copies, from the lock commit,
//    of the files this series and the last applied series touch. Then writes
//    each file whose bytes differ from the tree's, and deletes files only a
//    patch had created. Unchanged files keep their mtime: the build compares
//    mtimes, and a fresh one on BRANDING alone recompiles about 200 files.
//    A patch that fails leaves the tree as it was.
// 3. Copies engine/src into the tree (//jaal), writing only files that
//    changed so the build doesn't recompile what it doesn't need to.
//
// Safe to run again after editing engine/src or a patch.

import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { ENGINE, checkTreeCommit, chromiumSrc, filesAtCommit, lock, matchesPatchedFile, ownFiles, patchedFiles, run, series } from "./lib";
import { holdSlot } from "./slot";

const src = chromiumSrc();
checkTreeCommit(src);
// Rewriting the tree under someone else's compile breaks their build.
await holdSlot("apply");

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

// Keep both sets until the tree is written so a later run also restores
// files a crash left half done, even if it comes from a different branch.
savePaths(resetPaths);
const stock = filesAtCommit(src, lock().commit, resetPaths);
const binary = new Set(patches.flatMap(patchedFiles).filter((f) => f.binary).map((f) => f.path));
// Outside any git repo, so `git apply` works there as a plain patch tool.
const clean = mkdtempSync(join(tmpdir(), "jaal-apply-"));
let written = 0;
let removed = 0;
try {
  for (const [path, data] of stock) {
    mkdirSync(dirname(join(clean, path)), { recursive: true });
    writeFileSync(join(clean, path), data);
  }
  for (const patch of patches) {
    // The user's core.autocrlf would turn LF into CRLF here.
    run(["git", "-c", "core.autocrlf=false", "apply", join(ENGINE, "patches", patch)], clean);
    console.log(`applied          ${patch}`);
  }
  for (const path of resetPaths) {
    const target = join(src, path);
    const want = existsSync(join(clean, path)) ? readFileSync(join(clean, path)) : undefined;
    const have = existsSync(target) ? readFileSync(target) : undefined;
    if (want === undefined) {
      if (have !== undefined) {
        rmSync(target);
        removed++;
      }
      continue;
    }
    // A Windows checkout with core.autocrlf has CRLF in text files where the
    // patched copy has LF; that counts as unchanged, as in check.ts.
    if (have !== undefined && matchesPatchedFile(want, have, binary.has(path))) continue;
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, want);
    written++;
  }
} finally {
  rmSync(clean, { recursive: true, force: true });
}
// The index of a touched path goes back to the lock commit, as
// `git checkout <lock> -- <path>` used to leave it. A file only a patch
// creates stays untracked.
const tracked = resetPaths.filter((path) => stock.has(path));
// The paths go through stdin: with Helium's patches they pass Windows'
// 32,767-character command line limit.
if (tracked.length > 0) {
  run(["git", "--literal-pathspecs", "reset", "-q", "--pathspec-from-file=-", "--pathspec-file-nul", lock().commit], src, {
    input: tracked.join("\0"),
  });
}
savePaths(paths);
console.log(`patched files: ${written} written, ${removed} removed, ${resetPaths.length - written - removed} unchanged`);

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
