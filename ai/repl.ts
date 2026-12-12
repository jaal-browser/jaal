import type { BrowserSandbox, Repl } from "./browser-sandbox";
import { browserToolHandler, parseBrowserTool, scriptHost, type BrowserRequest } from "./browser-tools";

const LIMIT = 120_000;
// The script has to hear of a timeout before QuickJS ends it, or the browser
// call it waits on would answer the next script.
const GRACE = 1_000;

/** A script's `fetch`. The browser process checks it and sends it. */
export type FetchRequest = { method: "fetch"; title: string; [field: string]: unknown };

/**
 * `jaal repl` for one outside session. Its QuickJS context opens on the first
 * script, and top-level bindings last until `close`.
 */
export function replSession(dispatch: (request: BrowserRequest | FetchRequest) => Promise<unknown>, sandbox: BrowserSandbox) {
  const tool = browserToolHandler(dispatch, undefined, undefined, undefined, true);
  const ended = new AbortController();
  let context: Repl | undefined;
  let running = false;
  return {
    async run(input: unknown): Promise<string> {
      const { title, code } = parse(input);
      if (ended.signal.aborted) throw new Error("The session ended");
      if (running) throw new Error("A script is already running in this session");
      running = true;
      const timeout = new AbortController();
      const timer = setTimeout(() => timeout.abort(new Error("The script ran longer than 120 seconds")), LIMIT - GRACE);
      try {
        context ??= sandbox.open();
        const host = scriptHost(tool, title, 256);
        return await context.run(code, AbortSignal.any([ended.signal, timeout.signal]), async (name, args, signal) => {
          if (name === "fetch") {
            const call = args && typeof args === "object" ? args : {};
            return { text: JSON.stringify(await dispatch({ ...call, method: "fetch", title })) };
          }
          if (name !== "list_tabs") return host(name, args, signal);
          const tabs = await dispatch({ method: "tabs", title });
          return { text: JSON.stringify(Array.isArray(tabs) ? tabs : []) };
        });
      } finally {
        clearTimeout(timer);
        running = false;
      }
    },
    close() {
      ended.abort(new Error("The session ended"));
      context?.close();
    },
  };
}

/** The step the user sees, and the code. */
export function parse(input: unknown): { title: string; code: string } {
  const { title, code, ...rest } = input && typeof input === "object" ? input as Record<string, unknown> : {};
  if (Object.keys(rest).length) throw new Error(`Unexpected argument ${Object.keys(rest)[0]}`);
  if (typeof code !== "string" || !code.trim() || code.includes("\0") || Buffer.byteLength(code) > 32_768) {
    throw new Error("Expected code of up to 32 KiB");
  }
  return { title: parseBrowserTool("tabs", { title }).title, code };
}
