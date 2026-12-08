import { tokens } from "./browser-format";

const resultCaps: Record<string, number> = {
  tabs: 1200, open: 4000, snapshot: 4000, act: 1500, read: 4000, find: 600,
  screenshot: 4000, sign_in: 40, request_takeover: 1560, run: 1000, task: 1500,
};
const maxSteps = 64;
// 64 steps at section 4's 1,600-token p90 is about 100,000 tool-result tokens.
const maxTurnResultTokens = 100_000;
const maxCallBytes = 64 * 1024;

type Limit = "steps" | "result-tokens";

function budgetMessage(limit: Limit) {
  return limit === "steps" ? `Stopped after ${maxSteps} steps. Say continue to keep going.`
    : "Stopped after reaching the tool result limit. Say continue to keep going.";
}

export function turnToolBudget(onLimit: (message: string) => void = () => {}) {
  let steps = 0;
  let remaining = maxTurnResultTokens;
  let limit: Limit | undefined;
  const stop = (reason: Limit) => {
    if (limit) return;
    limit = reason;
    onLimit(budgetMessage(reason));
  };
  return {
    reserve(name: string, input: unknown, browser: boolean) {
      const cap = browser ? resultCaps[name] ?? 4000 : 4000;
      const text = JSON.stringify(input ?? null);
      if (Buffer.byteLength(text) > maxCallBytes) throw new Error("Tool arguments exceed 64 KiB.");
      if (limit || steps >= maxSteps) throw new Error("This turn reached its tool budget.");
      if (browser && name === "act" && typeof input === "object" && input && "actions" in input &&
          Array.isArray(input.actions) && input.actions.length > 20) {
        throw new Error("A browser action batch can contain up to 20 actions.");
      }
      steps++;
      const lastStep = steps === maxSteps;
      let settled = false;
      const settle = () => {
        if (settled) return false;
        settled = true;
        if (lastStep) stop("steps");
        return true;
      };
      return {
        result(text: string) {
          const used = tokens(text);
          if (!settle()) return;
          if (used > cap) throw new Error(`Tool result exceeds ${cap} tokens.`);
          if (used > remaining) {
            stop("result-tokens");
            throw new Error("This turn reached its tool result limit.");
          }
          remaining -= used;
          if (remaining === 0) stop("result-tokens");
        },
        failed() { settle(); },
      };
    },
  };
}

export type TurnToolBudget = ReturnType<typeof turnToolBudget>;
