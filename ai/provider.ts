// Drivers and instances follow T3 Code's provider model. See third_party/t3code.
import type { McpServerConfig } from "./mcp";

export type Terminal = "completed" | "interrupted" | "cancelled" | "failed";
/** Why a turn failed, so the thread can say what to do: wait for the reset, or sign in. */
export type ErrorKind = "usage_limit" | "auth" | "provider";
export type ProviderEvent =
  | { kind: "session"; nativeId: string }
  | { kind: "turn"; turnId: string }
  | { kind: "delta"; text: string; itemId: string }
  | { kind: "approval"; requestId: string; title: string; detail: string }
  | { kind: "resolved"; requestId: string }
  /** One step of a turn: a search, a page read, a command. `url` gives the line its site's icon. */
  | { kind: "tool"; itemId: string; title: string; url?: string; status: "running" | "completed" | "failed" }
  | { kind: "terminal"; status: Terminal; error?: string; errorKind?: ErrorKind; resetsAt?: number };

/** A quota failure, in the same words for every provider. `resetsAt` is in milliseconds. */
export function usageLimit(name: string, resetsAt?: number): Extract<ProviderEvent, { kind: "terminal" }> {
  return {
    kind: "terminal", status: "failed", errorKind: "usage_limit", error: `You've reached your ${name} usage limit.`,
    ...(resetsAt !== undefined && Number.isFinite(resetsAt) && resetsAt > 0 ? { resetsAt } : {}),
  };
}

/** The failure a thread shows: a limit also says when it ends, with the day when that isn't soon. */
export function failureText({ error, resetsAt }: Extract<ProviderEvent, { kind: "terminal" }>, now = Date.now()) {
  if (!error || resetsAt === undefined || resetsAt <= now) return error;
  const when = new Intl.DateTimeFormat(undefined, {
    ...(resetsAt - now > 20 * 3_600_000 ? { weekday: "long" } : {}), hour: "numeric", minute: "2-digit",
  }).format(resetsAt);
  return `${error} It resets ${when}.`;
}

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
    /** The provider's own reasoning effort ID, such as "high". Unset keeps the driver's pick. */
    effort?: string;
    /** Codex's fast service tier, picked in the thread's model picker. */
    fast?: boolean;
    browserMcpUrl?: string;
    /** The user's servers for this thread, values filled in, plus jaal-skills. */
    mcpServers?: [string, McpServerConfig][];
    smallJob?: boolean;
    /** In a thread, lines added to its instructions: the skills it can load. In a
     * small job, what replaces its tab-sorting instructions, such as for titles. */
    instructions?: string;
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
  /** The reasoning efforts this model accepts, lowest first, as the provider's own IDs. */
  efforts?: string[];
  /** One of `efforts`: what the provider uses when none is sent. */
  defaultEffort?: string;
  /** Listed under "Show older models". */
  legacy?: boolean;
  new?: boolean;
}

/**
 * A `/` command the thread's prompt box offers: the agent's own command,
 * such as Codex's /compact, or a skill. The agent reads the typed `/name`.
 */
export interface Command {
  name: string;
  description: string;
  kind: "command" | "skill";
}

export interface ProbeResult {
  status: Status;
  /** Who is signed in, such as "you@example.com · Plus". Never a token. */
  account?: string;
  /** Why it isn't usable, in words for the user. */
  detail?: string;
  models: Model[];
  commands?: Command[];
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
  if (mode === "fake") return (await import("./fake")).fakeDrivers(root);
  const { createCodex, codexProbe, codexSignIn, codexSignOut } = await import("./codex");
  const { claude, claudeProbe, claudeSignIn, claudeSignOut } = await import("./claude");
  const codex = createCodex();
  return {
    codex: { name: "Codex", run: codex.driver, probe: codexProbe, signIn: codexSignIn, signOut: codexSignOut,
      warm: codex.warm, close: codex.close },
    claude: { name: "Claude Code", run: claude, probe: () => claudeProbe(), signIn: claudeSignIn, signOut: claudeSignOut },
  };
}
