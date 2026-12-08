import { REPO, run } from "./lib";

// The steps of the Windows workflow's build job that compile jaal and Chromium.
// A run that passed them proves its engine sources compile, even if a later
// browser check failed.
const compileSteps = ["Compile jaal sources and standalone headers", "Build the engine"];
// The scripts and workflow that decide which files reach the Chromium tree and
// which objects get compiled. build.ts is left out on purpose: the local
// stamp runs it with the dev args, never with the workflow's own, so the stamp
// says nothing about how the workflow drives it either.
const compileScripts = [
  "engine/scripts/apply.ts", "engine/scripts/check.ts", "engine/scripts/compile-check.ts",
  "engine/scripts/lib.ts", "engine/scripts/sync.ts", ".github/workflows/engine-windows.yml",
];
const cppSource = /\.(?:c|cc|cpp|h|hh|hpp|m|mm)$/;

export type RunView = {
  headSha: string;
  workflowName: string;
  displayTitle?: string;
  args: string;
  jobs: { name: string; steps: { name: string; conclusion: string }[] }[];
};

function startsLiteral(source: string, i: number): boolean {
  if (source[i] === '"') return true;
  if (source[i] !== "'") return false;
  // A quote inside a number such as 1'000 separates digits; after an
  // encoding prefix such as u8 it opens a character literal.
  const word = /[\w']*$/.exec(source.slice(Math.max(0, i - 64), i))?.[0] ?? "";
  return !/^\d/.test(word);
}

// Drops comments and collapses whitespace outside string and character
// literals, so two versions compare equal only when the compiler sees the same
// tokens. Line breaks stay, since they end preprocessor directives.
export function cppTokens(source: string): string {
  let out = "";
  let gap = "";
  let i = 0;
  const emit = (text: string) => { if (out) out += gap; gap = ""; out += text; };
  const blank = (kind: string) => { if (gap !== "\n") gap = kind; };
  while (i < source.length) {
    const c = source[i];
    const raw = /^(?:u8|u|U|L)?R"([^(\s]*)\(/.exec(source.slice(i, i + 24));
    if (raw && !/\w/.test(source[i - 1] ?? "")) {
      const close = `)${raw[1]}"`;
      const end = source.indexOf(close, i + raw[0].length);
      const stop = end < 0 ? source.length : end + close.length;
      emit(source.slice(i, stop));
      i = stop;
    } else if (startsLiteral(source, i)) {
      let j = i + 1;
      while (j < source.length && source[j] !== c && source[j] !== "\n") j += source[j] === "\\" ? 2 : 1;
      emit(source.slice(i, j + 1));
      i = j + 1;
    } else if (source.startsWith("//", i)) {
      // A backslash at the end of the line continues the comment onto the next.
      const end = /(?<!\\)\r?\n/.exec(source.slice(i));
      i = end ? i + end.index : source.length;
      blank(" ");
    } else if (source.startsWith("/*", i)) {
      const end = source.indexOf("*/", i + 2);
      i = end < 0 ? source.length : end + 2;
      blank(" ");
    } else if (/\s/.test(c)) {
      blank(c === "\n" ? "\n" : " ");
      i += 1;
    } else {
      emit(c);
      i += 1;
    }
  }
  return out;
}

// Compile inputs that differ between the compiled run and HEAD in more than
// C++ comments or whitespace.
// `extra` adds scripts that count only for the caller, as build.ts does for an
// engine that ships again.
export function engineChanges(base: string, head: string, repo = REPO, extra: string[] = []): string[] {
  const read = (sha: string, path: string) => {
    const file = run(["git", "show", `${sha}:${path}`], repo, { allowFail: true });
    return file.ok ? file.out : undefined;
  };
  // Git drops a path that matches any exclude, so the scripts need their own diff.
  const diff = (...paths: string[]) => run(["git", "diff", "--name-only", base, head, "--", ...paths], repo).out
    .split("\n").map((line) => line.trim()).filter(Boolean);
  const changed = [...diff("engine/", ":(exclude)engine/scripts/"), ...diff(...compileScripts, ...extra)];
  return changed.filter((path) => {
    if (!cppSource.test(path)) return true;
    const before = read(base, path);
    const after = read(head, path);
    return before === undefined || after === undefined || cppTokens(before) !== cppTokens(after);
  });
}

// Why the run in `view` cannot stand in for a local compile check of `head`
// with `args`, or undefined when it can.
export function compiledInProblem(
  view: RunView, head: string, args: string, changes: (base: string) => string[],
): string | undefined {
  if (view.workflowName !== "Engine (Windows)") return `Run ${view.workflowName} is not the Windows engine workflow.`;
  const steps = view.jobs.find((job) => job.name === "build")?.steps ?? [];
  const failed = compileSteps.filter((name) => steps.find((step) => step.name === name)?.conclusion !== "success");
  if (failed.length) return `The run did not pass: ${failed.join(", ")}.`;
  if (view.args !== args) return `The run built ${view.args || "unknown args"}, not ${args}.`;
  if (view.headSha === head) return;
  const changed = changes(view.headSha);
  if (changed.length) {
    return `Compile inputs changed since ${view.headSha.slice(0, 12)}: ${changed.join(", ")}.`;
  }
}

// Reads a workflow run, with the GN args its build job used, and fetches its
// head commit. Returns why it could not as a string.
export function readRun(runId: string, repository: string): RunView | string {
  const gh = (...flags: string[]) => run(["gh", "run", "view", runId, "--repo", repository, ...flags], REPO, { allowFail: true });
  const view = gh("--json", "headSha,workflowName,displayTitle,jobs");
  if (!view.ok) return `Could not read run ${runId}: ${view.err.trim()}`;
  const parsed = JSON.parse(view.out) as Omit<RunView, "args" | "jobs"> & { jobs: (RunView["jobs"][number] & { databaseId: number })[] };
  const build = parsed.jobs.find((job) => job.name === "build");
  // The dispatch inputs are not in the run's JSON. The build job prints its
  // environment, ARGS included, at the top of each step.
  const log = build ? gh("--log", "--job", String(build.databaseId)) : undefined;
  const runArgs = /\bARGS: (\S+)/.exec(log?.out ?? "")?.[1] ?? "";
  const known = () => run(["git", "cat-file", "-e", `${parsed.headSha}^{commit}`], REPO, { allowFail: true }).ok;
  if (!known()) run(["git", "fetch", "--quiet", "origin", parsed.headSha], REPO, { allowFail: true });
  if (!known()) return `Could not fetch ${parsed.headSha}, the head of run ${runId}.`;
  return { ...parsed, args: runArgs };
}

export function checkCompiledIn(runId: string, repository: string, head: string, args: string): string | undefined {
  if (!/^\d+$/.test(runId)) return `--compiled-in takes a workflow run ID, not ${runId}.`;
  const view = readRun(runId, repository);
  if (typeof view === "string") return view;
  return compiledInProblem(view, head, args, (base) => engineChanges(base, head));
}
