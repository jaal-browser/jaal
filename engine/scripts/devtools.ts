import { devToolsHttp } from "./accept";

export type Target = { id: string; type: string; url: string; title: string; webSocketDebuggerUrl: string };
type Command = { method: string; params?: object };

/// Empty until the browser's DevTools port answers.
export function targets(profile: string): Target[] {
  try {
    return JSON.parse(devToolsHttp(profile, "/json")) as Target[];
  } catch {
    return [];
  }
}

export const pages = (profile: string) => targets(profile).filter((target) => target.type === "page");

/// A target can close between the /json read and the connect, and a key the
/// browser swallows may never be answered, so every wait is bounded and a
/// check fails with the command's name instead of hanging. With
/// `skipLastAnswer`, the last command isn't waited for: Page.crash never
/// answers.
export async function send<T = unknown>(target: Target | undefined, commands: Command[], skipLastAnswer = false): Promise<T[]> {
  if (!target) throw new Error("no DevTools target to send to");
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  const replies = new Map<number, (data: { result?: T; error?: T }) => void>();
  socket.onmessage = (message) => {
    const data = JSON.parse(String(message.data));
    replies.get(data.id)?.(data);
  };
  const within = <R>(what: string, promise: Promise<R>) => {
    let timer: Timer | undefined;
    return Promise.race([
      promise,
      new Promise<never>((_, reject) => {
        timer = setTimeout(() => reject(new Error(`DevTools: no answer to ${what} in 10 s`)), 10_000);
        socket.addEventListener("close", () => reject(new Error(`DevTools: ${target.url} closed during ${what}`)));
      }),
    ]).finally(() => clearTimeout(timer));
  };
  try {
    await within("the connect", new Promise((resolve) => (socket.onopen = resolve)));
    const answers: T[] = [];
    for (const [index, command] of commands.entries()) {
      const answer = new Promise<T>((resolve) => replies.set(index + 1, (data) => resolve((data.result ?? data.error) as T)));
      socket.send(JSON.stringify({ id: index + 1, ...command }));
      if (skipLastAnswer && index === commands.length - 1) await Bun.sleep(300);
      else answers.push(await within(command.method, answer));
    }
    return answers;
  } finally {
    socket.close();
  }
}

/// An inactive page drops DevTools' keys and clicks, and the check's window
/// may lose activation to whatever the laptop's user is doing, so the page
/// is told to act focused first.
export const FOCUS: Command = { method: "Emulation.setFocusEmulationEnabled", params: { enabled: true } };

export const CTRL = 2;
export const SHIFT = 8;

/// A native key code makes DevTools pass the key through the browser's key
/// path, where jaal's shortcuts are, instead of only to the page.
export const keyPress = (code: number, modifiers = 0): Command[] =>
  ["rawKeyDown", "keyUp"].map((type) => ({
    method: "Input.dispatchKeyEvent",
    params: { type, windowsVirtualKeyCode: code, nativeVirtualKeyCode: code, modifiers },
  }));

export const click = (x: number, y: number): Command[] =>
  ["mousePressed", "mouseReleased"].map((type) => ({
    method: "Input.dispatchMouseEvent",
    params: { type, x, y, button: "left", clickCount: 1 },
  }));

export const evaluate = (expression: string): Command => ({
  method: "Runtime.evaluate",
  params: { expression, returnByValue: true },
});
