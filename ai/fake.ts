import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { CLAUDE_MODELS, claudeProtocol } from "./claude";
import { codexProtocol } from "./codex";
import claudeFixture from "./fixtures/claude-reply.jsonl" with { type: "text" };
import fixture from "./fixtures/codex-sidebar.jsonl" with { type: "text" };
import type { Driver, Drivers, Model, ProviderDriver } from "./provider";

export function replay(traffic: string, delay = 180): ProviderDriver {
  return {
    start({ nativeId, emit }) {
      let resume: (() => void) | undefined;
      let timer: ReturnType<typeof setTimeout> | undefined;
      let closed = false;
      const protocol = codexProtocol((frame) => {
        if ("result" in frame) queueMicrotask(() => resume?.());
      }, emit);
      const frames = traffic.trim().split("\n");
      const encoder = new TextEncoder();
      const next = () => {
        if (closed) return;
        const row = frames.shift();
        if (row === undefined) {
          protocol.finish({ kind: "terminal", status: "failed", error: "The recorded provider disconnected" });
          return;
        }
        const frame = JSON.parse(row);
        protocol.ingest(encoder.encode(row + "\n"));
        if (frame.id !== undefined && frame.method?.endsWith("/requestApproval")) resume = next;
        else timer = setTimeout(next, delay);
      };
      timer = setTimeout(() => {
        protocol.session(nativeId ?? "fixture-thread");
        next();
      }, delay);
      return {
        async steer() { protocol.active(); },
        async interrupt() { protocol.finish({ kind: "terminal", status: "interrupted" }); },
        answer: protocol.answer,
        close() {
          closed = true;
          clearTimeout(timer);
        },
      };
    },
  };
}

export const fake: ProviderDriver = {
  start(input) {
    if (!input.smallJob) return replay(fixture, 85).start(input);
    const timer = setTimeout(() => {
      const data = JSON.parse(input.prompt.slice(input.prompt.lastIndexOf("\n") + 1));
      const space = data.spaces.find((space: { name: string }) => space.name === "Dev")?.id;
      const moves = space === undefined ? [] : (data.tabs ?? [])
        .filter((tab: { title: string }) => tab.title.startsWith("Fixture"))
        .map((tab: { id: number; title: string }) => [
          tab.id, space, Number(tab.title.slice("Fixture ".length)) >= 18 ? "Fixture notes" : null,
          "Fixture belongs in Dev",
        ]);
      const result = data.words
        ? { space, domain: "github.com", keyword: null }
        : { moves, related: [] };
      input.emit({ kind: "delta", itemId: "cleanup", text: JSON.stringify(result) });
      input.emit({ kind: "terminal", status: "completed" });
    }, 85);
    return {
      async steer() {},
      async interrupt() { clearTimeout(timer); },
      answer() {},
      close() { clearTimeout(timer); },
    };
  },
};

/** Replays recorded Claude Agent SDK messages through the real decoder. */
export function replayClaude(traffic: string, delay = 85): ProviderDriver {
  return {
    start({ emit }) {
      const protocol = claudeProtocol(emit);
      const rows = traffic.trim().split("\n");
      let timer: ReturnType<typeof setTimeout> | undefined;
      const next = () => {
        const row = rows.shift();
        if (row === undefined) {
          protocol.finish({ kind: "terminal", status: "failed", error: "The recorded provider disconnected" });
          return;
        }
        protocol.ingest(JSON.parse(row));
        if (!protocol.ended) timer = setTimeout(next, delay);
      };
      timer = setTimeout(next, delay);
      return {
        async steer() {},
        async interrupt() {
          protocol.interrupting();
          protocol.finish({ kind: "terminal", status: protocol.started ? "interrupted" : "cancelled" });
        },
        answer: protocol.answer,
        close: () => clearTimeout(timer),
      };
    },
  };
}

// As the real providers listed them on 2026-12-07.
const FAKE_CODEX_MODELS: Model[] = [
  { id: "gpt-6.2-sol", name: "GPT-6.2-Sol", default: true },
  { id: "gpt-6.2-astra", name: "GPT-6.2-Astra" },
  { id: "gpt-6.1-terra", name: "GPT-6.1 Terra" },
  { id: "gpt-6-luna", name: "GPT-6-Luna", small: true },
];

/**
 * Providers for checks and screenshots: Codex signed in, Claude signed out
 * until the check signs in. Sign-in state lives in the test profile.
 */
export function fakeDrivers(root: string): Drivers {
  const file = join(root, "fake-providers.json");
  const read = (): Record<string, boolean> => {
    try {
      return JSON.parse(readFileSync(file, "utf8"));
    } catch {
      return { codex: true, claude: false };
    }
  };
  const set = (id: string, signedIn: boolean) => {
    mkdirSync(root, { recursive: true });
    writeFileSync(file, JSON.stringify({ ...read(), [id]: signedIn }));
  };
  const driver = (id: string, name: string, account: string, models: Model[], run: ProviderDriver): Driver => ({
    name,
    run,
    async probe() {
      return read()[id] ? { status: "signedIn", account, models } : { status: "signedOut", models };
    },
    async signIn() { set(id, true); },
    async signOut() { set(id, false); },
  });
  return {
    codex: driver("codex", "Codex", "kai@example.com · Plus", FAKE_CODEX_MODELS, fake),
    claude: driver("claude", "Claude Code", "kai@example.com · Max", CLAUDE_MODELS, replayClaude(claudeFixture)),
  };
}
