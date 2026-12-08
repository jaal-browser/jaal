import { expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fakeDrivers } from "./fake";
import { type Drivers, instance, listProviders, pickModel } from "./provider";

const temporary = () => mkdtempSync(join(tmpdir(), "jaal-ai-providers-"));

test("the provider list shows each instance's status, account and models", async () => {
  const root = temporary();
  try {
    const list = await listProviders(fakeDrivers(root), 42);
    expect(list.version).toBe(1);
    expect(list.checkedAt).toBe(42);
    expect(list.instances.map(({ id, name, status, account }) => ({ id, name, status, account }))).toEqual([
      { id: "codex", name: "Codex", status: "signedIn", account: "kai@example.com · Plus" },
      { id: "claude", name: "Claude Code", status: "signedOut", account: undefined },
    ]);
    expect(list.instances[0]!.models.find((model) => model.default)?.id).toBe("gpt-6.2-sol");
    expect(list.instances[1]!.models.find((model) => model.small)?.id).toBe("haiku");
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("signing in and out changes what the next list reports", async () => {
  const root = temporary();
  try {
    const drivers = fakeDrivers(root);
    await instance(drivers, "claude").signIn();
    await instance(drivers, "codex").signOut();
    const statuses = (await listProviders(fakeDrivers(root))).instances.map((item) => item.status);
    expect(statuses).toEqual(["signedOut", "signedIn"]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("a provider that fails to answer is listed with its error, not dropped", async () => {
  const drivers: Drivers = {
    claude: {
      name: "Claude Code", run: { start: () => { throw new Error("unused"); } },
      probe: async () => { throw new Error("Claude Code didn't answer."); },
      signIn: async () => {}, signOut: async () => {},
    },
  };
  expect((await listProviders(drivers, 1)).instances).toEqual([
    { id: "claude", driver: "claude", name: "Claude Code", status: "error", detail: "Claude Code didn't answer.", models: [] },
  ]);
  expect(() => instance(drivers, "toString")).toThrow("Unknown AI provider");
});

test("a chosen model falls back to the account's default, or its small model for small jobs", () => {
  const models = [
    { id: "big", name: "Big", default: true },
    { id: "other", name: "Other" },
    { id: "mini", name: "Mini", small: true },
  ];
  expect(pickModel(models, "other")).toBe("other");
  expect(pickModel(models, "retired-model")).toBe("big");
  expect(pickModel(models, "", true)).toBe("mini");
  expect(pickModel([], "")).toBe("");
});

test("jaal-ai providers prints the list and caches it for Settings", async () => {
  const profile = temporary();
  try {
    const run = Bun.spawnSync([process.execPath, join(import.meta.dir, "main.ts"), "providers", profile, "fake"]);
    expect(run.exitCode).toBe(0);
    const printed = JSON.parse(run.stdout.toString());
    expect(printed.instances.map((item: { status: string }) => item.status)).toEqual(["signedIn", "signedOut"]);
    expect(JSON.parse(readFileSync(join(profile, "jaal-ai", "providers.json"), "utf8"))).toEqual(printed);
    const signIn = Bun.spawnSync([process.execPath, join(import.meta.dir, "main.ts"), "sign-in", profile, "claude", "fake"]);
    expect(JSON.parse(signIn.stdout.toString())).toEqual({ ok: true });
  } finally {
    rmSync(profile, { recursive: true, force: true });
  }
});
