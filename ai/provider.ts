// Drivers and instances follow T3 Code's provider model. See third_party/t3code.
import type { RequestKind } from "./events";
export type Terminal = "completed" | "interrupted" | "cancelled" | "failed";
/** Why a turn failed, so the thread can say what to do: wait for the reset, or sign in. */
export type ErrorKind = "usage_limit" | "auth" | "provider";
export type ProviderEvent =
  | { kind: "session"; nativeId: string }
  | { kind: "turn"; turnId: string }
  | { kind: "delta"; text: string; itemId: string }
  | { kind: "message-end"; itemId: string; text?: string }
  | { kind: "approval"; requestId: string; title: string; detail: string; category?: RequestKind }
  | { kind: "resolved"; requestId: string }
  | { kind: "tool"; itemId: string; title: string; status: "running" | "completed" | "failed"; category?: "tool" | "browser" | "thought" }
  | { kind: "terminal"; status: Terminal; error?: string; errorKind?: ErrorKind; resetsAt?: number; reusable?: boolean };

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
    toolServers?: Record<string, string>;
    skillInstructions?: string;
    smallJob?: boolean;
    emit: (event: ProviderEvent) => void;
  }): ProviderTurn;
}

/** "installed" means the CLI exists but couldn't say whether it is signed in. */
export type Status = "missing" | "installed" | "signedIn" | "signedOut" | "error";

export interface Model {
  id: string;
  name: string;
  /** The provider's own default for this account. */
  default?: boolean;
  /** Fast and cheap enough for tab cleanup and titles. */
  small?: boolean;
}

export interface ProbeResult {
  status: Status;
  /** Who is signed in, such as "you@example.com · Plus". Never a token. */
  account?: string;
  /** Why it isn't usable, in words for the user. */
  detail?: string;
  models: Model[];
}

/** One integration (T3's driver): how to run turns, check sign-in and sign in. */
export interface Driver {
  name: string;
  run: ProviderDriver;
  probe(): Promise<ProbeResult>;
  signIn(): Promise<void>;
  signOut(): Promise<void>;
  warm?(cwd: string, model?: string): Promise<void>;
  close?(): void;
}

/** One account of a driver (T3's instance). jaal has one per driver for now. */
export interface Instance extends ProbeResult {
  id: string;
  driver: string;
  name: string;
}

/** What `jaal-ai providers` prints and caches for Settings and the composer. */
export interface ProviderList {
  version: 1;
  checkedAt: number;
  instances: Instance[];
}

export type Drivers = Record<string, Driver>;

export async function listProviders(drivers: Drivers, now = Date.now()): Promise<ProviderList> {
  const instances = await Promise.all(Object.entries(drivers).map(async ([id, driver]): Promise<Instance> => {
    const probe = await driver.probe().catch((error): ProbeResult => ({
      status: "error", detail: error instanceof Error ? error.message : String(error), models: [],
    }));
    return { id, driver: id, name: driver.name, ...probe };
  }));
  return { version: 1, checkedAt: now, instances };
}

export function instance(drivers: Drivers, id: unknown): Driver {
  if (typeof id !== "string" || !Object.hasOwn(drivers, id)) throw new Error("Unknown AI provider");
  return drivers[id]!;
}

/**
 * The model a thread or a small job uses: the chosen one when the instance
 * still offers it, else the instance's default. An empty ID lets the
 * provider pick.
 */
export function pickModel(models: Model[], chosen: string, small = false): string {
  if (chosen && models.some((model) => model.id === chosen)) return chosen;
  const fallback = small ? models.find((model) => model.small) : models.find((model) => model.default);
  return fallback?.id ?? "";
}

/** The drivers jaal ships, or recorded ones for checks (JAAL_AI_PROVIDER=fake). */
export async function drivers(root: string, mode: string): Promise<Drivers> {
  if (mode === "fake" || mode === "core-replay") {
    const recorded = (await import("./fake")).fakeDrivers(root);
    if (mode === "core-replay") {
      const { codexCoreReplay, claudeCoreReplay } = await import("./core-replay");
      recorded.codex.run = codexCoreReplay;
      recorded.claude.run = claudeCoreReplay;
      const probe = recorded.claude.probe;
      recorded.claude.probe = async () => ({ ...await probe(), status: "signedIn" });
    }
    return recorded;
  }
  const { createCodex, codexProbe, codexSignIn, codexSignOut } = await import("./codex");
  const { claude, claudeProbe, claudeSignIn, claudeSignOut } = await import("./claude");
  const codex = createCodex();
  return {
    codex: { name: "Codex", run: codex.driver, probe: codexProbe, signIn: codexSignIn, signOut: codexSignOut,
      warm: codex.warm, close: codex.close },
    claude: { name: "Claude Code", run: claude, probe: () => claudeProbe(), signIn: claudeSignIn, signOut: claudeSignOut },
  };
}
