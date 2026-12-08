import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { REPO, ownFiles, run } from "./lib";

export const compileStamp = join(REPO, "target", "jaal-compile-check.sha");

export function cleanHead(): string | undefined {
  if (run(["git", "status", "--porcelain"], REPO).out) return;
  return run(["git", "rev-parse", "HEAD"], REPO).out.trim();
}

export function generateHeaderChecks(src: string, out: string): number {
  const headers = ownFiles(src).filter(({ to }) => to.endsWith(".h"));
  for (const { to } of headers) {
    const header = relative(join(src, "jaal"), to).replaceAll("\\", "/");
    const path = join(out, "gen", "jaal", "compile_check", `${header}.cc`);
    const contents = `#include "jaal/${header}"\n`;
    mkdirSync(dirname(path), { recursive: true });
    if (Bun.file(path).size === contents.length && readFileSync(path, "utf8") === contents) continue;
    writeFileSync(path, contents);
  }
  return headers.length;
}

export function jaalObjects(src: string, out: string, headerCount: number): string[] {
  // A source set's phony target also builds dependent libraries. Request its
  // individual objects so Ninja only follows prerequisites for compilation.
  const objects = (target: string) =>
    [...readFileSync(join(out, "obj", "jaal", `${target}.ninja`), "utf8")
      .matchAll(/^build (\S+\.(?:obj|o)): (?:cc|cxx|objc|objcxx) (\S+)/gm)];
  const production = objects("jaal");
  const headers = objects("compile_check_headers");
  const inputs = new Set(production.map((match) => match[2]));
  const missing = ownFiles(src)
    .filter(({ to }) => to.endsWith(".cc") || (process.platform === "darwin" && to.endsWith(".mm")))
    .map(({ to }) => relative(out, to).replaceAll("\\", "/"))
    .filter((path) => !inputs.has(path));
  if (!production.length || missing.length || headers.length !== headerCount) {
    throw new Error(`Missing jaal source objects: ${missing.join(", ") || "none"}. Expected ${headerCount} header checks, found ${headers.length}.`);
  }
  console.log(`Compiling ${production.length} jaal sources and ${headers.length} standalone headers.`);
  return [...production, ...headers].map((match) => match[1]);
}
