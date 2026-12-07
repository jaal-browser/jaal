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

export const fake = replay(fixture, 85);
