import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const REPO = join(import.meta.dir, "..");
const ALLOWLIST = join(import.meta.dir, "slop-allow.json");
export const MAX_LINES = 800;

const SOURCE = /\.(rs|ts|cc|h|mm)$/;
const SKIPPED = /^(third_party\/|crates\/jaal-engine-sys\/src\/bindings\.rs$|scripts\/slop(\.test)?\.ts$)|\.d\.ts$/;
const SCRIPTS = /^(engine\/scripts|ai|tools|scripts)\/.*\.ts$/;

const MARKER = /(\/\/|\/\*)\s.*\b(TODO|FIXME|XXX|HACK)\b/;
const CODE = /^(let|const|var|fn|pub|use|import|export|return|if|for|while|match|auto|struct|class|impl)\b.*[;{]$|^[\w.:>-]+\(.*\);$|^[{}]$/;
const NARRATION = /^(Now (we|the|it)|Here (we|is)|First,|Next,|Then we|Finally,|Step \d|This (function|method|helper)|Previously|No longer|Changed (to|from)|Updated (to|from)|Fixed:|We (now|then)|Let's)\b/;
const TS_SUPPRESSION = /@ts-(ignore|nocheck|expect-error)|eslint-disable|biome-ignore/;
const TS_ANY = /\bas any\b|[:<,(|]\s*any\b/;
const STRINGS_AND_COMMENTS = /"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|\/\/.*$/g;
const EXCEPTION = /\/\/ slop-ok: \S+ \S+ \S+/;

export type Finding = { path: string; line: number; rule: string; text?: string };
export type Allowlist = { files: Record<string, number>; exceptions: number };

export function scanText(path: string, text: string): Finding[] {
  const findings: Finding[] = [];
  text.split("\n").forEach((source, index) => {
    if (EXCEPTION.test(source)) return;
    const found = (rule: string) => findings.push({ path, line: index + 1, rule, text: source.trim() });
    const comment = /^\s*\/\/(\/|!)?\s?(.*)$/.exec(source);
    const body = comment?.[2]?.trim() ?? "";
    if (MARKER.test(source)) found("leftover marker: finish the work or delete the note");
    if (comment && !comment[1] && CODE.test(body)) found("commented-out code: delete it, git keeps history");
    if (comment && NARRATION.test(body)) found("narrating comment: say why, or delete it");
    const code = source.replace(STRINGS_AND_COMMENTS, '""');
    if (path.endsWith(".ts") && (TS_SUPPRESSION.test(source) || TS_ANY.test(code))) found("type escape: give it a real type");
  });
  return findings;
}

export function countExceptions(texts: string[]): number {
  return texts.reduce((sum, text) => sum + text.split("\n").filter((line) => EXCEPTION.test(line)).length, 0);
}

export function checkAllowlist(sizes: Record<string, number>, exceptions: number, allowed: Allowlist): Finding[] {
  const findings: Finding[] = [];
  const list = "scripts/slop-allow.json";
  for (const [path, lines] of Object.entries(sizes)) {
    const limit = allowed.files[path] ?? MAX_LINES;
    if (lines > limit) findings.push({ path, line: lines, rule: `file over ${limit} lines: split it or cut it` });
  }
  for (const [path, limit] of Object.entries(allowed.files)) {
    const lines = sizes[path];
    if (lines === undefined || lines <= MAX_LINES) findings.push({ path: list, line: 0, rule: `remove ${path}, it fits now` });
    else if (lines < limit) findings.push({ path: list, line: 0, rule: `lower ${path} to ${lines} (bun scripts/slop.ts --shrink)` });
  }
  if (exceptions > allowed.exceptions) {
    findings.push({ path: list, line: 0, rule: `${exceptions} slop-ok exceptions, ${allowed.exceptions} allowed: fix the code instead` });
  } else if (exceptions < allowed.exceptions) {
    findings.push({ path: list, line: 0, rule: `lower exceptions to ${exceptions} (bun scripts/slop.ts --shrink)` });
  }
  return findings;
}

export function shrink(sizes: Record<string, number>, exceptions: number, allowed: Allowlist): Allowlist {
  const files = Object.entries(allowed.files)
    .filter(([path]) => (sizes[path] ?? 0) > MAX_LINES)
    .map(([path, limit]) => [path, Math.min(limit, sizes[path]!)]);
  return { files: Object.fromEntries(files), exceptions: Math.min(exceptions, allowed.exceptions) };
}

export function unusedExports(files: Record<string, string>, others: string): Finding[] {
  const users = new Map<string, Set<string>>();
  for (const [path, text] of [...Object.entries(files), ["", others] as const]) {
    for (const word of new Set(text.match(/[A-Za-z_$][\w$]*/g))) {
      if (!users.has(word)) users.set(word, new Set());
      users.get(word)!.add(path);
    }
  }
  const findings: Finding[] = [];
  for (const [path, text] of Object.entries(files)) {
    text.split("\n").forEach((source, index) => {
      const [, kind, name] = /^export\s+(?:default\s+)?(?:async\s+)?(function\*?|const|let|class|type|interface|enum)\s+([A-Za-z_$][\w$]*)/.exec(source) ?? [];
      if (!name || [...users.get(name)!].some((user) => user !== path)) return;
      const signature = (kind === "type" || kind === "interface") && text.split(/[^\w$]+/).filter((word) => word === name).length > 1;
      if (!signature) {
        findings.push({ path, line: index + 1, rule: "unused export: drop `export`, or delete it if nothing uses it", text: name });
      }
    });
  }
  return findings;
}

function withoutTestModules(text: string): string {
  const start = /^\s*#\[cfg\(test\)\]\s*\n\s*mod tests\s*\{/m.exec(text);
  if (!start) return text;
  let depth = 0;
  for (let at = start.index + start[0].length - 1; at < text.length; at++) {
    if (text[at] === "{") depth++;
    if (text[at] === "}" && --depth === 0) return text.slice(0, start.index) + withoutTestModules(text.slice(at + 1));
  }
  return text.slice(0, start.index);
}

export function deadRust(files: Record<string, string>): Finding[] {
  const code = Object.entries(files)
    .filter(([path]) => !/(^|\/)tests(\.rs$|\/)/.test(path))
    .map(([path, text]) => [path, withoutTestModules(text)] as const);
  const uses = new Map<string, number>();
  for (const [, text] of code) for (const word of text.match(/[A-Za-z_]\w*/g) ?? []) uses.set(word, (uses.get(word) ?? 0) + 1);
  const findings: Finding[] = [];
  for (const [path, text] of code) {
    text.split("\n").forEach((source, index) => {
      if (/extern|no_mangle/.test(source)) return;
      const name = /^\s*pub(?:\([^)]*\))?\s+(?:const\s+|async\s+|unsafe\s+)*(?:fn|const|static)\s+([A-Za-z_]\w*)/.exec(source)?.[1];
      if (name && uses.get(name) === 1) findings.push({ path, line: index + 1, rule: "dead code: only tests use it, delete it", text: name });
    });
  }
  return findings;
}

function tracked(): string[] {
  const list = Bun.spawnSync(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], { cwd: REPO });
  if (list.exitCode !== 0) throw new Error("git ls-files failed");
  return list.stdout.toString().split("\0").filter(Boolean).filter((path) => !path.startsWith("third_party/"));
}

if (import.meta.main) {
  const paths = tracked();
  const read = (path: string) => readFileSync(join(REPO, path), "utf8");
  const texts = Object.fromEntries(paths.filter((path) => SOURCE.test(path) && !SKIPPED.test(path)).map((path) => [path, read(path)]));
  const sizes = Object.fromEntries(Object.entries(texts).map(([path, text]) => [path, text.split("\n").length - 1]));
  const exceptions = countExceptions(Object.values(texts));
  let allowed: Allowlist = JSON.parse(read("scripts/slop-allow.json"));
  if (process.argv.includes("--shrink")) {
    allowed = shrink(sizes, exceptions, allowed);
    writeFileSync(ALLOWLIST, `${JSON.stringify(allowed, null, 2)}\n`);
  }
  const scripts = Object.fromEntries(paths.filter((path) => SCRIPTS.test(path)).map((path) => [path, read(path)]));
  const others = paths.filter((path) => /\.(ya?ml|ps1|json|md)$/.test(path)).map(read).join("\n");
  const findings = [
    ...Object.entries(texts).flatMap(([path, text]) => scanText(path, text)),
    ...checkAllowlist(sizes, exceptions, allowed),
    ...unusedExports(scripts, others),
    ...deadRust(Object.fromEntries(Object.entries(texts).filter(([path]) => path.endsWith(".rs")))),
  ];
  for (const { path, line, rule, text } of findings) console.error(`${path}:${line}: ${rule}${text ? `  ${text}` : ""}`);
  if (findings.length) {
    console.error(`\n${findings.length} slop finding(s). Fix the code; don't loosen the check.`);
    process.exit(1);
  }
}
