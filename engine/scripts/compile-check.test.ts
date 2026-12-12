import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { patchedChromiumObjects, targetBatches } from "./compile-check";

test("the compile gate selects upstream objects named by the patch series", () => {
  const src = mkdtempSync(join(tmpdir(), "jaal-patched-object-"));
  try {
    const out = join(src, "out", "Release");
    const worker = "content/browser/service_worker/embedded_worker_instance.cc";
    const mac = "components/remote_cocoa/app_shim/bridge.mm";
    const header = "content/browser/service_worker/embedded_worker_instance.h";
    for (const path of [worker, mac, header]) {
      const file = join(src, path);
      mkdirSync(dirname(file), { recursive: true });
      writeFileSync(file, "");
    }
    const ninja = join(out, "obj", "content", "browser", "browser.ninja");
    mkdirSync(dirname(ninja), { recursive: true });
    const workerObject = "obj/content/browser/browser/embedded_worker_instance.obj";
    writeFileSync(ninja, [
      `build ${workerObject}: cxx ../../${worker} || obj/dependency.stamp`,
      "build obj/content/browser/browser/other.obj: cxx ../../content/browser/other.cc",
    ].join("\n"));

    expect(patchedChromiumObjects(src, out, [worker, worker, mac, header], "win32"))
      .toEqual([workerObject]);
    const otherPlatforms = [
      "chrome/common/chrome_paths_linux.cc", "chrome/common/chrome_paths_android.cc",
      "chrome/browser/extensions/api/messaging/launch_context_posix.cc", "base/mac/foundation_util.cc",
    ];
    for (const path of otherPlatforms) {
      mkdirSync(dirname(join(src, path)), { recursive: true });
      writeFileSync(join(src, path), "");
    }
    expect(patchedChromiumObjects(src, out, [worker, ...otherPlatforms], "win32")).toEqual([workerObject]);
    expect(() => patchedChromiumObjects(src, out, [worker, otherPlatforms[0]], "linux"))
      .toThrow(`No Chromium compile target for patched sources: ${otherPlatforms[0]}`);
    expect(() => patchedChromiumObjects(src, out, [worker, mac], "darwin"))
      .toThrow(`No Chromium compile target for patched sources: ${mac}`);
  } finally {
    rmSync(src, { recursive: true, force: true });
  }
});

test("the compile gate skips a source the series drops from the build, not one a build file still names", () => {
  const src = mkdtempSync(join(tmpdir(), "jaal-dropped-source-"));
  try {
    const out = join(src, "out", "Release");
    const dropped = "chrome/browser/permissions/prediction_service/permissions_ai_ui_selector.cc";
    const listed = "chrome/browser/permissions/prediction_service/still_listed.cc";
    for (const path of [dropped, listed]) {
      mkdirSync(dirname(join(src, path)), { recursive: true });
      writeFileSync(join(src, path), "");
    }
    writeFileSync(join(src, "chrome/browser/permissions/BUILD.gn"),
      'source_set("permissions") {\n  sources = [ "prediction_service/still_listed.cc" ]\n}\n');
    mkdirSync(join(out, "obj"), { recursive: true });

    expect(patchedChromiumObjects(src, out, [dropped], "win32")).toEqual([]);
    expect(() => patchedChromiumObjects(src, out, [dropped, listed], "win32"))
      .toThrow(`No Chromium compile target for patched sources: ${listed}`);
  } finally {
    rmSync(src, { recursive: true, force: true });
  }
});

test("the compile gate splits its objects into command lines cmd.exe accepts", () => {
  const objects = Array.from({ length: 190 }, (_, index) => `obj/chrome/browser/browser/patched_source_number_${index}.obj`);
  const batches = targetBatches(objects, 6000);
  expect(batches.flat()).toEqual(objects);
  expect(batches.length).toBeGreaterThan(1);
  for (const batch of batches) expect(batch.join(" ").length).toBeLessThan(6000);
  expect(targetBatches(["chrome"], 6000)).toEqual([["chrome"]]);
});
