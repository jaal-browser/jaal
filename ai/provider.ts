export type Terminal = "completed" | "interrupted" | "cancelled" | "failed";
export type ProviderEvent =
  | { kind: "session"; nativeId: string }
  | { kind: "turn"; turnId: string }
  | { kind: "delta"; text: string; itemId: string }
  | { kind: "approval"; requestId: string; title: string; detail: string }
  | { kind: "resolved"; requestId: string }
  | { kind: "terminal"; status: Terminal; error?: string };

export interface ProviderTurn {
  steer(text: string): Promise<void>;
  interrupt(): Promise<void>;
  answer(requestId: string, accept: boolean): void;
  close(): void;
}

export interface ProviderDriver {
  start(input: {
    cwd: string;
    prompt: string;
    nativeId: string | null;
    model?: string;
    browserMcpUrl?: string;
    emit: (event: ProviderEvent) => void;
  }): ProviderTurn;
}

export interface ProviderInstance {
  id: string;
  driver: ProviderDriver;
}
