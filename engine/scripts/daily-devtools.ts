// One browser connection keeps crash notifications from every target, even
// while the check is interacting with a different tab.
type Params = Record<string, unknown>;
type Event = { method: string; params: Params; sessionId?: string };
type Reply = { result?: unknown; error?: { message: string } };

export type Target = { targetId: string; type: string; url: string; title: string };

export class DevTools {
  private id = 0;
  private replies = new Map<number, (reply: Reply) => void>();
  private listeners = new Set<(event: Event) => void>();

  private constructor(private socket: WebSocket) {
    socket.addEventListener("message", ({ data }) => {
      const message = JSON.parse(String(data));
      if (message.id !== undefined) this.replies.get(message.id)?.(message);
      else this.listeners.forEach((listener) => listener(message));
    });
    socket.addEventListener("close", () => {
      for (const reply of this.replies.values()) reply({ error: { message: "connection closed" } });
    });
  }

  static async connect(url: string): Promise<DevTools> {
    const socket = new WebSocket(url);
    try {
      await new Promise<void>((resolve, reject) => {
        const timer = setTimeout(() => reject(new Error("DevTools connection timed out")), 5_000);
        socket.addEventListener("open", () => { clearTimeout(timer); resolve(); }, { once: true });
        socket.addEventListener("error", () => { clearTimeout(timer); reject(new Error("DevTools connection failed")); }, { once: true });
      });
      return new DevTools(socket);
    } catch (error) {
      socket.close();
      throw error;
    }
  }

  get connected() {
    return this.socket.readyState === WebSocket.OPEN;
  }

  async send<T = unknown>(method: string, params: Params = {}, sessionId?: string): Promise<T> {
    if (!this.connected) throw new Error("DevTools connection closed");
    const id = ++this.id;
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      return await new Promise<T>((resolve, reject) => {
        timer = setTimeout(() => reject(new Error(`${method} timed out`)), 10_000);
        this.replies.set(id, (reply) => {
          if (reply.error) reject(new Error(`${method}: ${reply.error.message}`));
          else resolve(reply.result as T);
        });
        this.socket.send(JSON.stringify({ id, method, params, sessionId }));
      });
    } finally {
      clearTimeout(timer);
      this.replies.delete(id);
    }
  }

  listen(listener: (event: Event) => void): () => void {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  }

  async pages(): Promise<Target[]> {
    const { targetInfos } = await this.send<{ targetInfos: Target[] }>("Target.getTargets");
    return targetInfos.filter((target) => target.type === "page");
  }

  async page(targetId: string) {
    const { sessionId } = await this.send<{ sessionId: string }>("Target.attachToTarget", { targetId, flatten: true });
    return new Page(this, targetId, sessionId);
  }

  close() {
    this.socket.close();
  }
}

export class Page {
  constructor(private browser: DevTools, readonly id: string, private sessionId: string) {}

  send<T = unknown>(method: string, params?: Params) {
    return this.browser.send<T>(method, params, this.sessionId);
  }

  detach() {
    return this.browser.send("Target.detachFromTarget", { sessionId: this.sessionId });
  }

  evaluate<T>(expression: string, userGesture = false) {
    return this.send<{ result: { value: T }; exceptionDetails?: { text: string; exception?: { description: string } } }>(
      "Runtime.evaluate", { expression, userGesture, returnByValue: true, awaitPromise: true },
    ).then(({ result, exceptionDetails }) => {
      if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
      return result.value;
    });
  }

  async key(key: string, code: number, modifiers = 0) {
    await this.send("Emulation.setFocusEmulationEnabled", { enabled: true });
    try {
      for (const type of ["rawKeyDown", "keyUp"]) {
        await this.send("Input.dispatchKeyEvent", {
          type, key, windowsVirtualKeyCode: code, nativeVirtualKeyCode: code, modifiers,
        });
      }
    } finally {
      await this.send("Emulation.setFocusEmulationEnabled", { enabled: false });
    }
  }

  async click(x: number, y: number) {
    for (const type of ["mousePressed", "mouseReleased"]) {
      await this.send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
    }
  }
}
