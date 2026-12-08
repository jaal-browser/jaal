import { codexProtocol } from "./codex";
import fixture from "./fixtures/codex-sidebar.jsonl" with { type: "text" };
import type { ProviderDriver } from "./provider";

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

const recorded = replay(fixture, 85);

export const fake: ProviderDriver = {
  start(input) {
    const { browserMcpUrl, emit, nativeId } = input;
    const fixture = process.env.JAAL_AI_BROWSER_FIXTURE_URL;
    if (!browserMcpUrl && !fixture) return recorded.start(input);
    const abort = new AbortController();
    const titles: Record<string, string> = {
      tabs: "Listing fixture tabs", open: "Opening the fixture",
      snapshot: "Reading the fixture", act: "Using the fixture form",
    };
    const call = async (name: string, args: object) => {
      if (!browserMcpUrl) throw new Error("Browser tools are unavailable.");
      const response = await fetch(browserMcpUrl, {
        method: "POST",
        headers: { "content-type": "application/json", accept: "application/json, text/event-stream" },
        body: JSON.stringify({
          jsonrpc: "2.0", id: 1, method: "tools/call",
          params: { name, arguments: { ...args, title: titles[name] } },
        }),
        signal: abort.signal,
      });
      const result = (await response.json()).result;
      if (!response.ok || !result || result.isError) {
        throw new Error(result?.content[0]?.text ?? "Fixture browser tool failed");
      }
      return result.content[0].text as string;
    };
    const run = async () => {
      emit({ kind: "session", nativeId: nativeId ?? "fixture-browser-thread" });
      emit({ kind: "turn", turnId: "fixture-browser-turn" });
      if (!browserMcpUrl) {
        emit({ kind: "delta", itemId: "fixture-browser-result", text: "Browser tools are unavailable." });
      } else if (!fixture) {
        emit({ kind: "delta", itemId: "fixture-browser-result", text: await call("tabs", {}) });
      } else {
        const url = new URL(fixture);
        if (url.protocol !== "http:" || url.hostname !== "127.0.0.1") {
          throw new Error("The fake browser fixture must use loopback HTTP");
        }
        const { tab } = JSON.parse(await call("open", { url: url.href }));
        const snapshot = async () => JSON.parse(await call("snapshot", { tab })).nodes as
          { name: string; ref: string }[];
        const find = (nodes: { name: string; ref: string }[], name: string) =>
          nodes.find((node) => node.name === name)?.ref;
        const field = find(await snapshot(), "Fixture note");
        if (!field) throw new Error("The fixture has no note field");
        await call("act", { tab, actions: [{ type: "fill", ref: field, text: "from the agent" }] });
        emit({ kind: "delta", itemId: "fixture-browser-status", text: "I filled the fixture note." });
        let submit: string | undefined;
        for (let attempt = 0; attempt < 60 && !abort.signal.aborted; ++attempt) {
          submit = find(await snapshot(), "Submit after takeover");
          if (submit) break;
          await Bun.sleep(250);
        }
        if (!submit) throw new Error("The fixture is still waiting for takeover");
        await call("act", { tab, actions: [{ type: "click", ref: submit }] });
        emit({ kind: "delta", itemId: "fixture-browser-result", text: "I sent the fixture form." });
      }
      emit({ kind: "terminal", status: "completed" });
    };
    void run().catch((error) => {
      if (!abort.signal.aborted) emit({ kind: "terminal", status: "failed", error: String(error) });
    });
    return {
      async steer() { throw new Error("The browser fixture does not support steering"); },
      async interrupt() { emit({ kind: "terminal", status: "interrupted" }); },
      answer() { throw new Error("The browser fixture has no provider approvals"); },
      close() { abort.abort(); },
    };
  },
};
