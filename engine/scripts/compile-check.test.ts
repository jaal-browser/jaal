import { expect, test } from "bun:test";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { generateHeaderChecks, jaalObjects, patchedChromiumObjects, targetBatches } from "./compile-check";
import { ownFiles } from "./lib";

test("Mac checks require the Cocoa adapter and exclude Windows glass sources and headers", () => {
  const src = mkdtempSync(join(tmpdir(), "jaal-mac-objects-"));
  try {
    const out = join(src, "out", "Mac");
    const folder = join(out, "obj", "jaal");
    mkdirSync(folder, { recursive: true });
    const headers = generateHeaderChecks(src, "darwin");
    const glass = join(src, "jaal", "compile_check", "glass_accent_win.h.cc");
    expect(existsSync(glass)).toBe(false);
    writeFileSync(join(folder, "compile_check_headers.ninja"), Array.from({ length: headers },
      (_, i) => `build header${i}.o: cxx header${i}.cc`).join("\n"));
    const ninja = join(folder, "jaal.ninja");
    const shared = ownFiles(src).filter(({ to }) => to.endsWith(".cc") && !to.endsWith("_win.cc"));
    const edges = shared.map(({ to }, i) => `build source${i}.o: cxx ${relative(out, to).replaceAll("\\", "/")}`);
    writeFileSync(ninja, edges.join("\n"));
    expect(() => jaalObjects(src, out, headers, "darwin")).toThrow("browser_window_mac.mm");
    edges.push("build window.o: objcxx ../../jaal/browser_window_mac.mm");
    writeFileSync(ninja, edges.join("\n"));
    expect(jaalObjects(src, out, headers, "darwin")).toContain("window.o");
    generateHeaderChecks(src, "win32");
    expect(existsSync(glass)).toBe(true);
  } finally {
    rmSync(src, { recursive: true, force: true });
  }
});

// The two files GN writes beside build.ninja: the targets it generated and the
// build files it read.
function writeGnOutput(out: string, ninjaFiles: string[], buildFiles: string[]) {
  mkdirSync(out, { recursive: true });
  writeFileSync(join(out, "toolchain.ninja"), ninjaFiles.map((file) => `subninja ${file}\n`).join(""));
  writeFileSync(join(out, "build.ninja.d"), `build.ninja.stamp: ${buildFiles.map((file) => `../../${file}`).join(" ")}`);
}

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
    writeGnOutput(out, ["obj/content/browser/browser.ninja"], []);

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
    writeGnOutput(out, [], ["chrome/browser/permissions/BUILD.gn"]);

    expect(patchedChromiumObjects(src, out, [dropped], "win32")).toEqual([]);
    expect(() => patchedChromiumObjects(src, out, [dropped, listed], "win32"))
      .toThrow(`No Chromium compile target for patched sources: ${listed}`);
  } finally {
    rmSync(src, { recursive: true, force: true });
  }
});

test("the compile gate ignores a dropped target's files left in a reused output folder", () => {
  const src = mkdtempSync(join(tmpdir(), "jaal-stale-target-"));
  try {
    const out = join(src, "out", "Release");
    const source = "rlz/lib/lib_values.cc";
    mkdirSync(join(src, "rlz", "lib"), { recursive: true });
    writeFileSync(join(src, source), "");
    writeFileSync(join(src, "rlz", "BUILD.gn"), 'source_set("rlz_utils") {\n  sources = [ "lib/lib_values.cc" ]\n}\n');
    const object = "obj/rlz/rlz_utils/lib_values.obj";
    mkdirSync(join(out, "obj", "rlz"), { recursive: true });
    writeFileSync(join(out, "obj", "rlz", "rlz_utils.ninja"), `build ${object}: cxx ../../${source}\n`);

    writeGnOutput(out, ["obj/rlz/rlz_utils.ninja"], ["rlz/BUILD.gn"]);
    expect(patchedChromiumObjects(src, out, [source], "win32")).toEqual([object]);
    writeGnOutput(out, [], []);
    expect(patchedChromiumObjects(src, out, [source], "win32")).toEqual([]);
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
