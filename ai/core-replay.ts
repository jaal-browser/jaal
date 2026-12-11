import type { SDKMessage } from "@anthropic-ai/claude-agent-sdk";
import { claudeProtocol } from "./claude";
import { codexProtocol } from "./codex";
import recordedClaude from "./fixtures/claude-reply.jsonl" with { type: "text" };
import recordedCodex from "./fixtures/codex-reply.jsonl" with { type: "text" };
import type { ProviderDriver } from "./provider";

const codexRows = recordedCodex.trim().split("\n").map((row) => JSON.parse(row));
const claudeRows = recordedClaude.trim().split("\n").map((row) => JSON.parse(row) as SDKMessage);

export const codexCoreReplay: ProviderDriver = {
  start({ emit }) {
    const threadId = "fixture-thread";
    const turnId = "fixture-turn";
    const item = { id: "lookup", type: "mcpToolCall", tool: "Look up a page" };
    const protocol = codexProtocol((response) => {
      if (response.id !== 1 || !response.result) return;
      queueMicrotask(() => {
        protocol.ingestFrame({ method: "item/completed", params: {
          threadId, turnId, item: { ...item, status: response.result.action === "accept" ? "completed" : "failed" },
        } });
        for (const frame of codexRows.slice(1)) protocol.ingestFrame(frame);
      });
    }, emit, undefined, false);
    queueMicrotask(() => {
      protocol.session(threadId);
      protocol.ingestFrame(codexRows[0]);
      protocol.ingestFrame({ method: "item/started", params: { threadId, turnId, item } });
      protocol.ingestFrame({ id: 1, method: "mcpServer/elicitation/request", params: {
        threadId, turnId, serverName: "Fixture", mode: "form", message: "Look up this page?",
        requestedSchema: { type: "object", properties: {} },
      } });
    });
    return {
      answer: protocol.answer,
      async interrupt() { protocol.finish({ kind: "terminal", status: "interrupted" }); },
      async steer() { protocol.active(); },
      close() { protocol.finish({ kind: "terminal", status: "cancelled" }); },
    };
  },
};

export const claudeCoreReplay: ProviderDriver = {
  start({ emit }) {
    const protocol = claudeProtocol(emit);
    queueMicrotask(async () => {
      if (protocol.ended) return;
      for (const frame of claudeRows.slice(0, 2)) protocol.ingest(frame);
      const session_id = "fixture-session";
      protocol.ingest({
        type: "stream_event", session_id, parent_tool_use_id: null, uuid: crypto.randomUUID(),
        event: { type: "content_block_start", index: 1,
          content_block: { type: "tool_use", id: "search", name: "WebSearch", input: {} } },
      });
      const approved = await protocol.approval("WebSearch", { query: "jaal address bar" });
      if (protocol.ended) return;
      const reply: unknown = {
        type: "user", session_id, message: { content: [{ type: "tool_result", tool_use_id: "search", is_error: !approved }] },
      };
      protocol.ingest(reply as SDKMessage);
      for (const frame of claudeRows.slice(2)) protocol.ingest(frame);
    });
    return {
      answer: protocol.answer,
      async interrupt() { protocol.finish({ kind: "terminal", status: "interrupted" }); },
      async steer() {},
      close() { protocol.finish({ kind: "terminal", status: "cancelled" }); },
    };
  },
};
