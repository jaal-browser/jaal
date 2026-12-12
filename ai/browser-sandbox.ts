import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { CString, dlopen, ptr, suffix } from "bun:ffi";
import type { Frame } from "./jsonl";

const filename = (suffix === "dll" ? "" : "lib") + "jaal_quickjs." + suffix;

function load(path: string) {
  return dlopen(path, {
    jaal_quickjs_start: { args: ["ptr"], returns: "ptr" },
    jaal_quickjs_open: { args: [], returns: "ptr" },
    jaal_quickjs_run: { args: ["ptr", "ptr"], returns: "bool" },
    jaal_quickjs_poll: { args: ["ptr"], returns: "ptr" },
    jaal_quickjs_reply: { args: ["ptr", "ptr"], returns: "bool" },
    jaal_quickjs_close: { args: ["ptr"], returns: "void" },
  }).symbols;
}

/** A browser call's answer, or an error once `signal` aborts. */
async function answer(message: Frame, signal: AbortSignal, call: HostCall) {
  const { promise, reject } = Promise.withResolvers<never>();
  const abort = () => reject(signal.reason);
  signal.addEventListener("abort", abort, { once: true });
  try {
    signal.throwIfAborted();
    return await Promise.race([promise, call(message.call, JSON.parse(message.args), signal)]);
  } catch (error) {
    return { error: error instanceof Error ? error.message : String(error) };
  } finally {
    signal.removeEventListener("abort", abort);
  }
}

let native: ReturnType<typeof load> | undefined;
export async function browserSandbox(profile: string) {
  if (!native) {
    const files = Bun.embeddedFiles as (Blob & { name?: string })[];
    const embedded = files.find(file => file.name?.includes("jaal_quickjs") && file.name.endsWith("." + suffix));
    let path = join(import.meta.dir, "../target/debug", filename);
    if (embedded) {
      const data = Buffer.from(await embedded.arrayBuffer());
      const hash = new Bun.CryptoHasher("sha256").update(data).digest("hex");
      const directory = join(profile, "quickjs");
      mkdirSync(directory, { recursive: true });
      path = join(directory, hash + "." + suffix);
      try {
        writeFileSync(path, data, { flag: "wx" });
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
      }
      if (!readFileSync(path).equals(data)) throw new Error("QuickJS library did not match the embedded build");
    }
    if (!existsSync(path)) return undefined;
    native = load(path);
  }
  const lib = native;
  const run = async (source: string, signal: AbortSignal, call: HostCall, memory: ScriptMemory) => {
    const program = `globalThis.state = JSON.parse(${JSON.stringify(memory.json ?? "{}")});\n${source}\0`;
    const handle = lib.jaal_quickjs_start(ptr(Buffer.from(program)));
    if (!handle) throw new Error("Could not start QuickJS");
    try {
      while (!signal.aborted) {
        const event = lib.jaal_quickjs_poll(handle);
        if (!event) {
          await Bun.sleep(5);
          continue;
        }
        const message = JSON.parse(new CString(event).toString());
        if ("result" in message) {
          memory.json = typeof message.state === "string" ? message.state : undefined;
          return String(message.result);
        }
        if ("error" in message) throw new Error(String(message.error));
        signal.throwIfAborted();
        const reply = await answer(message, signal, call);
        if (signal.aborted) break;
        if (!lib.jaal_quickjs_reply(handle, ptr(Buffer.from(JSON.stringify(reply) + "\0")))) {
          throw new Error("QuickJS could not receive the browser tool reply");
        }
      }
      throw new Error("QuickJS run ended or exceeded the 60 second limit");
    } finally {
      lib.jaal_quickjs_close(handle);
    }
  };
  /** A context whose bindings outlive one script, until `close`. */
  const open = () => {
    const handle = lib.jaal_quickjs_open();
    if (!handle) throw new Error("Could not start QuickJS");
    let closed = false;
    return {
      async run(source: string, signal: AbortSignal, call: HostCall) {
        if (closed || !lib.jaal_quickjs_run(handle, ptr(Buffer.from(source + "\0")))) {
          throw new Error("QuickJS could not take the script");
        }
        // QuickJS ends the script itself, also after an abort, so its next
        // script never meets a reply meant for this one.
        while (!closed) {
          const event = lib.jaal_quickjs_poll(handle);
          if (!event) {
            await Bun.sleep(5);
            continue;
          }
          const message = JSON.parse(new CString(event).toString());
          if ("result" in message) return String(message.result);
          if ("error" in message) throw new Error(String(message.error));
          const reply = JSON.stringify(await answer(message, signal, call)) + "\0";
          if (!closed && !lib.jaal_quickjs_reply(handle, ptr(Buffer.from(reply)))) {
            throw new Error("QuickJS could not receive the browser tool reply");
          }
        }
        throw new Error("The session ended");
      },
      close() {
        if (!closed) lib.jaal_quickjs_close(handle);
        closed = true;
      },
    };
  };
  return Object.assign(run, { open });
}

export type HostCall = (name: string, args: unknown, signal: AbortSignal) => Promise<{ text: string } | { error: string }>;
export type ScriptMemory = { json?: string };
export type Repl = ReturnType<BrowserSandbox["open"]>;
export type BrowserSandbox = NonNullable<Awaited<ReturnType<typeof browserSandbox>>>;
