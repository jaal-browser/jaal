import { tokens } from "./browser-format";

const resultCaps: Record<string, number> = {
  tabs: 1200, open: 4000, snapshot: 4000, act: 1500, read: 4000, find: 600,
  screenshot: 4000, sign_in: 40, request_takeover: 1560, run: 1000, task: 1500,
};
const maxSteps = 64;
const maxTurnTokens = 32_000;
const maxCallBytes = 64 * 1024;

export function turnToolBudget() {
  let steps = 0;
  let remaining = maxTurnTokens;
  return {
    reserve(name: string, input: unknown, browser: boolean) {
      const cap = browser ? resultCaps[name] ?? 4000 : 4000;
      const text = JSON.stringify(input ?? null);
      if (Buffer.byteLength(text) > maxCallBytes) throw new Error("Tool arguments exceed 64 KiB.");
      const cost = tokens(text);
      if (steps >= maxSteps || cost + cap > remaining) throw new Error("This turn reached its tool budget.");
      if (browser && name === "act" && typeof input === "object" && input && "actions" in input &&
          Array.isArray(input.actions) && input.actions.length > 20) {
        throw new Error("A browser action batch can contain up to 20 actions.");
      }
      steps++;
      remaining -= cost + cap;
      return {
        result(text: string) {
          const used = tokens(text);
          if (used > cap) throw new Error(`Tool result exceeds ${cap} tokens.`);
          remaining += cap - used;
        },
        failed() { remaining += cap; },
      };
    },
  };
}

export type TurnToolBudget = ReturnType<typeof turnToolBudget>;
