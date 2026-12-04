import { afterEach, beforeEach, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { joinWaitlist, normalizeEmail, readWaitlist, setPlatform } from "./waitlist";

let folder: string;

beforeEach(() => {
  folder = mkdtempSync(path.join(tmpdir(), "jaal-waitlist-"));
  process.env.WAITLIST_FILE = path.join(folder, "nested", "waitlist.jsonl");
});

afterEach(() => {
  delete process.env.WAITLIST_FILE;
  rmSync(folder, { recursive: true, force: true });
});

test("an email is trimmed and lowercased", () => {
  expect(normalizeEmail("  Asha@Example.COM ")).toBe("asha@example.com");
});

test("text that isn't an email address is refused", () => {
  for (const bad of ["", "asha", "asha@", "@example.com", "asha@example", "a sha@example.com", "asha@example.c"]) {
    expect(normalizeEmail(bad)).toBeNull();
  }
  expect(normalizeEmail(`${"a".repeat(250)}@example.com`)).toBeNull();
});

test("joining saves the email with the time, and a second join changes nothing", async () => {
  const when = new Date("2026-12-03T10:00:00.000Z");
  expect(await joinWaitlist("asha@example.com", when)).toBe("joined");
  expect(await joinWaitlist("asha@example.com", new Date("2026-12-04T10:00:00.000Z"))).toBe("already");
  expect(await readWaitlist()).toEqual([{ email: "asha@example.com", joinedAt: "2026-12-03T10:00:00.000Z" }]);
});

test("signups that arrive together are all kept", async () => {
  const emails = Array.from({ length: 25 }, (_, index) => `person${index}@example.com`);
  const results = await Promise.all(emails.map((email) => joinWaitlist(email)));
  expect(results).toEqual(emails.map(() => "joined"));
  expect((await readWaitlist()).map((entry) => entry.email)).toEqual(emails);
});

test("the platform is recorded on the person's line", async () => {
  const when = new Date("2026-12-03T10:00:00.000Z");
  await joinWaitlist("asha@example.com", when);
  await joinWaitlist("ravi@example.com", when);
  expect(await setPlatform("ravi@example.com", "windows")).toBe(true);
  expect(readFileSync(process.env.WAITLIST_FILE!, "utf8")).toBe(
    '{"email":"asha@example.com","joinedAt":"2026-12-03T10:00:00.000Z"}\n' +
      '{"email":"ravi@example.com","joinedAt":"2026-12-03T10:00:00.000Z","platform":"windows"}\n',
  );
});

test("a platform for someone who isn't on the list is refused", async () => {
  expect(await setPlatform("nobody@example.com", "mac")).toBe(false);
  expect(await readWaitlist()).toEqual([]);
});
