// Adapted from T3 Code's effect-codex-app-server protocol. See third_party/t3code.
export type Frame = Record<string, any>; // slop-ok: Codex JSON-RPC frames are untyped wire data

export function jsonLines(push: (frame: Frame) => void) {
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let pending = "";
  return (chunk: Uint8Array) => {
    pending += decoder.decode(chunk, { stream: true });
    let newline: number;
    while ((newline = pending.indexOf("\n")) !== -1) {
      const line = pending.slice(0, newline);
      pending = pending.slice(newline + 1);
      if (line.length > 8 * 1024 * 1024) throw new Error("JSON line exceeds the size limit");
      if (line.trim()) {
        const value = JSON.parse(line);
        if (!value || Array.isArray(value) || typeof value !== "object") {
          throw new Error("Expected a JSON object");
        }
        push(value);
      }
    }
    if (pending.length > 8 * 1024 * 1024) throw new Error("JSON line exceeds the size limit");
  };
}

export const line = (frame: Frame) => JSON.stringify(frame) + "\n";
