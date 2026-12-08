import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { CString, dlopen, ptr, suffix } from "bun:ffi";

const filename = (suffix === "dll" ? "" : "lib") + "jaal_quickjs." + suffix;

function load(path: string) {
  return dlopen(path, {
    jaal_quickjs_start: { args: ["ptr"], returns: "ptr" },
    jaal_quickjs_poll: { args: ["ptr"], returns: "ptr" },
    jaal_quickjs_reply: { args: ["ptr", "ptr"], returns: "bool" },
    jaal_quickjs_close: { args: ["ptr"], returns: "void" },
  }).symbols;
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
  return async (source: string, signal: AbortSignal, call: HostCall, memory: ScriptMemory) => {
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
        let reply;
        const { promise, reject } = Promise.withResolvers<never>();
        const abort = () => reject(signal.reason);
        signal.addEventListener("abort", abort, { once: true });
        try {
          reply = await Promise.race([promise, call(message.call, JSON.parse(message.args), signal)]);
        } catch (error) {
          reply = { error: error instanceof Error ? error.message : String(error) };
        } finally {
          signal.removeEventListener("abort", abort);
        }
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
}

type HostCall = (name: string, args: unknown, signal: AbortSignal) => Promise<{ text: string } | { error: string }>;
export type ScriptMemory = { json?: string };
export type BrowserSandbox = NonNullable<Awaited<ReturnType<typeof browserSandbox>>>;
