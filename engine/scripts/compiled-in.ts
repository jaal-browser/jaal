import { REPO, run } from "./lib";

// The steps of the Windows workflow's build job that compile jaal and Chromium.
// A run that passed them proves its engine sources compile, even if a later
// browser check failed.
export const compileSteps = ["Compile jaal sources and standalone headers", "Build the engine"];
const engineSources = ["engine/", ":(exclude)engine/scripts/"];
const cppSource = /\.(?:c|cc|cpp|h|hh|hpp|m|mm)$/;

type RunView = {
  headSha: string;
  workflowName: string;
  jobs: { name: string; steps: { name: string; conclusion: string }[] }[];
};

// Drops comments and collapses whitespace outside string and character
// literals, so two versions compare equal only when the compiler sees the same
// tokens.
export function cppTokens(source: string): string {
  let out = "";
  let i = 0;
  const space = () => { if (out && !out.endsWith(" ")) out += " "; };
  while (i < source.length) {
    const c = source[i];
    const raw = /^R"([^(\s]*)\(/.exec(source.slice(i, i + 20));
    if (raw && !/\w/.test(source[i - 1] ?? "")) {
      const close = `)${raw[1]}"`;
      const end = source.indexOf(close, i + raw[0].length);
      const stop = end < 0 ? source.length : end + close.length;
      out += source.slice(i, stop);
      i = stop;
    } else if (c === '"' || (c === "'" && !/[0-9a-fA-F]/.test(source[i - 1] ?? ""))) {
      let j = i + 1;
      while (j < source.length && source[j] !== c && source[j] !== "\n") j += source[j] === "\\" ? 2 : 1;
      out += source.slice(i, j + 1);
      i = j + 1;
    } else if (source.startsWith("//", i)) {
      while (i < source.length && source[i] !== "\n") i += 1;
      space();
    } else if (source.startsWith("/*", i)) {
      const end = source.indexOf("*/", i + 2);
      i = end < 0 ? source.length : end + 2;
      space();
    } else if (/\s/.test(c)) {
      i += 1;
      space();
    } else {
      out += c;
      i += 1;
    }
  }
  return out.trim();
}


// Engine files that differ between the compiled run and HEAD in more than C++
// comments or whitespace. Scripts are left out: the workflow runs its own copy.
export function engineChanges(base: string, head: string, repo = REPO): string[] {
  const read = (sha: string, path: string) => {
    const file = run(["git", "show", `${sha}:${path}`], repo, { allowFail: true });
    return file.ok ? file.out : undefined;
  };
  const changed = run(["git", "diff", "--name-only", base, head, "--", ...engineSources], repo).out
    .split("\n").map((line) => line.trim()).filter(Boolean);
  return changed.filter((path) => {
    if (!cppSource.test(path)) return true;
    const before = read(base, path);
    const after = read(head, path);
    return before === undefined || after === undefined || cppTokens(before) !== cppTokens(after);
  });
}

// Why `runId` cannot stand in for a local compile check of `head`, or
// undefined when it can.
export function compiledInProblem(view: RunView, head: string, changes: (base: string) => string[]): string | undefined {
  if (view.workflowName !== "Engine (Windows)") return `Run ${view.workflowName} is not the Windows engine workflow.`;
  const steps = view.jobs.find((job) => job.name === "build")?.steps ?? [];
  const failed = compileSteps.filter((name) => steps.find((step) => step.name === name)?.conclusion !== "success");
  if (failed.length) return `The run did not pass: ${failed.join(", ")}.`;
  if (view.headSha === head) return;
  const changed = changes(view.headSha);
  if (changed.length) {
    return `Engine sources changed since ${view.headSha.slice(0, 12)}: ${changed.join(", ")}.`;
  }
}

export function checkCompiledIn(runId: string, repository: string, head: string): string | undefined {
  if (!/^\d+$/.test(runId)) return `--compiled-in takes a workflow run ID, not ${runId}.`;
  const view = run(["gh", "run", "view", runId, "--repo", repository, "--json", "headSha,workflowName,jobs"], REPO, { allowFail: true });
  if (!view.ok) return `Could not read run ${runId}: ${view.err.trim()}`;
  const parsed = JSON.parse(view.out) as RunView;
  const known = () => run(["git", "cat-file", "-e", `${parsed.headSha}^{commit}`], REPO, { allowFail: true }).ok;
  if (!known()) run(["git", "fetch", "--quiet", "origin", parsed.headSha], REPO, { allowFail: true });
  if (!known()) return `Could not fetch ${parsed.headSha}, the head of run ${runId}.`;
  return compiledInProblem(parsed, head, (base) => engineChanges(base, head));
}
