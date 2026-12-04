import { promises as fs } from "node:fs";
import path from "node:path";

export type Platform = "windows" | "mac";

export type Entry = {
  email: string;
  joinedAt: string;
  platform?: Platform;
};

// Signups live in one JSON-lines file. Set WAITLIST_FILE to move it; a host with a
// read-only disk (Vercel) needs a database behind these same three functions instead.
function waitlistFile(): string {
  return process.env.WAITLIST_FILE ?? path.join(process.cwd(), "data", "waitlist.jsonl");
}

const EMAIL_SHAPE = /^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/;
const EMAIL_MAX_LENGTH = 254;

/** The address trimmed and lowercased, or null when it isn't an email address. */
export function normalizeEmail(raw: string): string | null {
  const email = raw.trim().toLowerCase();
  if (email.length > EMAIL_MAX_LENGTH || !EMAIL_SHAPE.test(email)) return null;
  return email;
}

export function isPlatform(value: unknown): value is Platform {
  return value === "windows" || value === "mac";
}

// Two requests at once would both read the file before either writes, and one signup
// would be lost. Every read-then-write waits for the one before it.
let lastWrite: Promise<unknown> = Promise.resolve();
function oneAtATime<T>(work: () => Promise<T>): Promise<T> {
  const run = lastWrite.then(work, work);
  lastWrite = run.catch(() => undefined);
  return run;
}

export async function readWaitlist(): Promise<Entry[]> {
  let text: string;
  try {
    // The list is data written at run time, not a file to ship: keep Next from tracing the project for it.
    text = await fs.readFile(/*turbopackIgnore: true*/ waitlistFile(), "utf8");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return [];
    throw error;
  }
  return text
    .split("\n")
    .filter((line) => line.trim() !== "")
    .map((line) => JSON.parse(line) as Entry);
}

async function writeWaitlist(entries: Entry[]): Promise<void> {
  const file = waitlistFile();
  await fs.mkdir(path.dirname(file), { recursive: true });
  // Write beside the file and rename, so a crash mid-write can't leave half a list.
  const draft = `${file}.${process.pid}.tmp`;
  await fs.writeFile(draft, entries.map((entry) => JSON.stringify(entry)).join("\n") + "\n", "utf8");
  await fs.rename(draft, file);
}

/** Adds a normalized email. "already" means it was on the list, and nothing changed. */
export function joinWaitlist(email: string, now: Date = new Date()): Promise<"joined" | "already"> {
  return oneAtATime(async () => {
    const entries = await readWaitlist();
    if (entries.some((entry) => entry.email === email)) return "already";
    entries.push({ email, joinedAt: now.toISOString() });
    await writeWaitlist(entries);
    return "joined";
  });
}

/** Records which computer someone on the list uses. False when the email isn't on it. */
export function setPlatform(email: string, platform: Platform): Promise<boolean> {
  return oneAtATime(async () => {
    const entries = await readWaitlist();
    const entry = entries.find((candidate) => candidate.email === email);
    if (!entry) return false;
    entry.platform = platform;
    await writeWaitlist(entries);
    return true;
  });
}
