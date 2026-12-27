import { expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ENGINE } from "./lib";
import { adaptRelease, checkZip, markerText, ublockLock } from "./ublock";

const lock = ublockLock(`version = "1.0.0"
url = "https://example.test/uBlock0_1.0.0.chromium.zip"
sha256 = "${"0".repeat(64)}"
key = "QUJD"
`);

function release(background: string) {
  const dir = mkdtempSync(join(tmpdir(), "jaal-ublock-test-"));
  mkdirSync(join(dir, "js"));
  writeFileSync(join(dir, "manifest.json"), JSON.stringify({ name: "uBlock Origin", manifest_version: 2 }));
  writeFileSync(join(dir, "js", "background.js"), background);
  return dir;
}

test("a zip with another SHA-256 than the lock's is refused", () => {
  expect(() => checkZip(Buffer.from("not the release"), lock)).toThrow("ublock.lock pins");
});

test("the release gets jaal's key and keeps preloading on", () => {
  const dir = release("const hiddenSettingsDefault = {\n    prefetchingDisabled: true,\n};\n");
  try {
    adaptRelease(dir, lock);
    expect(JSON.parse(readFileSync(join(dir, "manifest.json"), "utf8")).key).toBe("QUJD");
    expect(readFileSync(join(dir, "js", "background.js"), "utf8")).toContain("prefetchingDisabled: false,");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a new key or a new edit unpacks the release again", () => {
  const installed = markerText(lock);
  expect(markerText(lock)).toBe(installed);
  expect(markerText({ ...lock, key: "REVG" })).not.toBe(installed);
  expect(markerText(lock, "another edit")).not.toBe(installed);
});

test("a release without the preloading default fails instead of shipping it on", () => {
  const dir = release("const hiddenSettingsDefault = {};\n");
  try {
    expect(() => adaptRelease(dir, lock)).toThrow("expected once");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("ublock.lock's key gives the id the engine trusts", () => {
  const digest = createHash("sha256").update(Buffer.from(ublockLock().key, "base64")).digest("hex");
  const id = [...digest.slice(0, 32)].map((c) => String.fromCharCode(97 + parseInt(c, 16))).join("");
  const header = readFileSync(join(ENGINE, "src", "jaal", "bundled_extension.h"), "utf8");
  expect(header).toContain(`"${id}"`);
  for (const algorithm of ["sha1", "sha256"]) {
    expect(header).toContain(`"${createHash(algorithm).update(id).digest("hex").toUpperCase()}"`);
  }
});
