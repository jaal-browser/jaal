// `bun run version:next [alpha|beta|stable|<version>]` bumps VERSION and
// starts docs/releases/<version>.md for the next release's notes. With no
// argument, a prerelease moves to its next number (0.1.0-alpha.3 to
// 0.1.0-alpha.4) and a stable version to its next patch.
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { REPO, jaalVersion } from "../engine/scripts/lib";

const shape = /^(\d+)\.(\d+)\.(\d+)(?:-(alpha|beta)\.(\d+))?$/;

export function nextVersion(current: string, kind = ""): string {
  const parts = shape.exec(current);
  if (!parts) throw new Error(`VERSION holds "${current}", not MAJOR.MINOR.PATCH with an optional -alpha.N or -beta.N`);
  const [major, minor, patch] = parts.slice(1, 4).map(Number);
  const stage = parts[4];
  const number = Number(parts[5]);
  const base = `${major}.${minor}.${patch}`;
  const nextMinor = `${major}.${minor + 1}.0`;
  if (kind === "") return stage ? `${base}-${stage}.${number + 1}` : `${major}.${minor}.${patch + 1}`;
  if (kind === "stable") return stage ? base : `${major}.${minor}.${patch + 1}`;
  if (kind === "alpha") {
    if (stage === "beta") throw new Error(`${current} is past alpha. Name the version to go back.`);
    return stage ? `${base}-alpha.${number + 1}` : `${nextMinor}-alpha.1`;
  }
  if (kind === "beta") {
    if (stage === "beta") return `${base}-beta.${number + 1}`;
    return stage ? `${base}-beta.1` : `${nextMinor}-beta.1`;
  }
  if (!shape.test(kind)) throw new Error(`Name alpha, beta, stable or a version such as 0.2.0-alpha.1, not "${kind}".`);
  if (kind === current) throw new Error(`VERSION is already ${current}.`);
  return kind;
}

if (import.meta.main) {
  const current = jaalVersion();
  const next = nextVersion(current, process.argv[2] ?? "");
  writeFileSync(join(REPO, "VERSION"), `${next}\n`);
  const notes = join(REPO, "docs", "releases", `${next}.md`);
  mkdirSync(join(REPO, "docs", "releases"), { recursive: true });
  if (!existsSync(notes)) writeFileSync(notes, `# jaal ${next}\n\n`);
  console.log(`VERSION: ${current} -> ${next}. Write what changed in docs/releases/${next}.md; a UI-only release needs it.`);
}
