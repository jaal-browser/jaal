import type { ErrorKind, ProviderEvent, Terminal } from "./provider";

export type RequestKind = "approval" | "question" | "sign-in" | "takeover";
type Step = {
  itemId: string;
  title: string;
  status: "running" | "completed" | "failed";
  category: "tool" | "browser" | "thought";
};
type Request = {
  requestId: string;
  category: RequestKind;
  title: string;
  detail: string;
  status: "open" | "resolved";
};

export type CoreEvent =
  | { type: "provider_session.updated"; instance: string; status: "ready"; phase: "thread_ready" }
  | { type: "provider_thread.updated"; nativeId: string }
  | { type: "provider_turn.updated"; turnId: string; status: "running" | Terminal }
  | { type: "message.updated"; itemId: string; role: "assistant"; text: string; done: boolean }
  | ({ type: "turn_item.updated" } & Step)
  | ({ type: "runtime_request.updated" } & Request)
  | { type: "thread.updated"; title: string; model?: string; instance: string }
  | { type: "turn.terminal"; status: Terminal; error?: string; errorKind?: ErrorKind; resetsAt?: number; reusable: boolean };

export function turnEvents(instance: string, publish: (event: CoreEvent) => void) {
  const messages = new Map<string, { text: string; done: boolean }>();
  const changed = new Set<string>();
  const tools = new Map<string, Step>();
  const requests = new Map<string, Request>();
  let turnId: string | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let ended = false;
  const flush = () => {
    clearTimeout(timer);
    timer = undefined;
    for (const itemId of changed) {
      const message = messages.get(itemId);
      if (message) publish({ type: "message.updated", role: "assistant", itemId, ...message });
    }
    changed.clear();
  };
  const resolve = (requestId: string) => {
    const request = requests.get(requestId);
    if (!request) return;
    requests.delete(requestId);
    publish({ ...request, type: "runtime_request.updated", status: "resolved" });
  };
  const finish = ({ status, error, errorKind, resetsAt, reusable }: Extract<ProviderEvent, { kind: "terminal" }>) => {
    ended = true;
    for (const [itemId, message] of messages) {
      if (!message.done) {
        message.done = true;
        changed.add(itemId);
      }
    }
    flush();
    for (const id of requests.keys()) resolve(id);
    for (const step of tools.values()) publish({ ...step, type: "turn_item.updated", status: "failed" });
    tools.clear();
    if (turnId) publish({ type: "provider_turn.updated", turnId, status });
    publish({ type: "turn.terminal", status, error, errorKind, resetsAt, reusable: reusable ?? true });
  };
  const emit = (event: ProviderEvent) => {
    if (ended) return;
    switch (event.kind) {
      case "session":
        publish({ type: "provider_session.updated", instance, status: "ready", phase: "thread_ready" });
        publish({ type: "provider_thread.updated", nativeId: event.nativeId });
        break;
      case "turn":
        turnId = event.turnId;
        publish({ type: "provider_turn.updated", turnId, status: "running" });
        break;
      case "delta": {
        const message = messages.get(event.itemId) ?? { text: "", done: false };
        if (message.done) break;
        message.text += event.text;
        messages.set(event.itemId, message);
        changed.add(event.itemId);
        timer ??= setTimeout(flush, 50);
        break;
      }
      case "message-end": {
        const message = messages.get(event.itemId) ?? (event.text ? { text: event.text, done: false } : undefined);
        if (!message || message.done) break;
        message.done = true;
        messages.set(event.itemId, message);
        changed.add(event.itemId);
        flush();
        break;
      }
      case "tool": {
        const { itemId, title, status, category = "tool" } = event;
        const step = { itemId, title, status, category };
        if (status === "running") tools.set(itemId, step);
        else tools.delete(itemId);
        publish({ type: "turn_item.updated", ...step });
        break;
      }
      case "approval": {
        const { requestId, title, detail, category = "approval" } = event;
        const request = { requestId, title, detail, category, status: "open" } as const;
        requests.set(requestId, request);
        publish({ type: "runtime_request.updated", ...request });
        break;
      }
      case "resolved":
        resolve(event.requestId);
        break;
      case "terminal":
        finish(event);
        break;
    }
  };
  return Object.assign(emit, {
    completeWithNotice(text: string) {
      emit({ kind: "delta", itemId: "jaal-tool-limit", text });
      emit({ kind: "terminal", status: "completed", reusable: true });
    },
  });
}
