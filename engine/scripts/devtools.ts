import { devToolsHttp } from "./accept";

export type Target = { id: string; type: string; url: string; title: string; webSocketDebuggerUrl: string };
type Command = { method: string; params?: object };

/// The browser's DevTools targets: pages, workers and extension pages.
/// Empty until the browser's DevTools port answers.
export function targets(profile: string): Target[] {
  try {
    return JSON.parse(devToolsHttp(profile, "/json")) as Target[];
  } catch {
    return [];
  }
}

export const pages = (profile: string) => targets(profile).filter((target) => target.type === "page");

/// Sends the commands to the target one after the other and returns each
/// one's result, or its error. With `skipLastAnswer`, the last command is
/// sent and not waited for, because Page.crash never answers.
export async function send<T = unknown>(target: Target | undefined, commands: Command[], skipLastAnswer = false): Promise<T[]> {
  if (!target) throw new Error("no DevTools target to send to");
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve) => (socket.onopen = resolve));
  const answers: T[] = [];
  for (const [index, command] of commands.entries()) {
    const answer = new Promise<T>((resolve) => {
      socket.onmessage = (message) => {
        const data = JSON.parse(String(message.data));
        if (data.id === index + 1) resolve(data.result ?? data.error);
      };
    });
    socket.send(JSON.stringify({ id: index + 1, ...command }));
    if (skipLastAnswer && index === commands.length - 1) await Bun.sleep(300);
    else answers.push(await answer);
  }
  socket.close();
  return answers;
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
