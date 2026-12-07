// `bun engine/scripts/check.ts`: is the Chromium tree exactly what the repo
// says it should be?
//
// - The tree is at chromium.lock's commit.
// - Applying patches/series to clean copies of the files it touches gives
//   the files in the tree byte for byte (line endings aside), without fuzz.
// - No other tracked Chromium file is modified.
// - //jaal matches engine/src and engine/public byte for byte.
//
// Fails with a list of every difference. Run it before every engine PR.

import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { ENGINE, checkTreeCommit, chromiumSrc, filesAtCommit, matchesPatchedFile, modifiedTrackedFiles, ownFiles, patchedFiles, run, series } from "./lib";

const src = chromiumSrc();
const problems: string[] = [];
checkTreeCommit(src);

const patches = series();
const touched = new Map<string, boolean>();
for (const { path, binary } of patches.flatMap(patchedFiles)) {
  touched.set(path, binary || touched.get(path) === true);
}

// Clean copies from the locked commit, outside any git repo so `git apply`
// works as a plain patch tool there.
const clean = mkdtempSync(join(tmpdir(), "jaal-check-"));
try {
  // A path the commit doesn't have is a file a patch creates.
  for (const [path, data] of filesAtCommit(src, "HEAD", [...touched.keys()])) {
    // As bytes: a patch may change a binary file, such as the app's icon.
    mkdirSync(dirname(join(clean, path)), { recursive: true });
    writeFileSync(join(clean, path), data);
  }
  for (const patch of patches) {
    const r = run(["git", "apply", join(ENGINE, "patches", patch)], clean, {
      allowFail: true,
    });
    if (!r.ok) problems.push(`${patch} doesn't apply cleanly to ${src}'s commit:\n${r.err}`);
  }
  for (const [path, binary] of touched) {
    // Byte for byte, or else as text without CR: a Windows checkout with
    // core.autocrlf has CRLF in its working files, while `git show` and the
    // patches use LF.
    if (!existsSync(join(clean, path))) continue; // its patch failed, reported above
    if (!existsSync(join(src, path))) {
      problems.push(`${path} is missing; run engine/scripts/apply.ts`);
      continue;
    }
    const wantBytes = readFileSync(join(clean, path));
    const haveBytes = readFileSync(join(src, path));
    if (!matchesPatchedFile(wantBytes, haveBytes, binary)) {
      problems.push(`${path} differs from what patches/series produces`);
    }
  }
} finally {
  rmSync(clean, { recursive: true, force: true });
}

for (const path of modifiedTrackedFiles(src)) {
  if (!touched.has(path)) problems.push(`${path} is modified but no patch in patches/series touches it`);
}

for (const { from, to } of ownFiles(src)) {
  if (!existsSync(to)) problems.push(`${to} is missing; run engine/scripts/apply.ts`);
  else if (!readFileSync(from).equals(readFileSync(to))) problems.push(`${to} differs from ${from}`);
}

if (problems.length) {
  console.error(problems.map((p) => `FAIL ${p}`).join("\n"));
  process.exit(1);
}
console.log(`ok: ${patches.length} patches, ${touched.size} Chromium files, //jaal matches engine/`);
