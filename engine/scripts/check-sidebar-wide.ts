// `bun engine/scripts/check-sidebar-wide.ts`: the sidebar dragged wide.
//
// The tabs' titles mix ASCII with emoji, so a title cut anywhere but at its
// end has a four-byte character near the cut. Dragging the sidebar wider
// over them crashed alpha.3 and alpha.4: GPUI measured each title again
// under the wider width with its font runs still cut to the narrower one,
// and DirectWrite sliced the title mid-character. Then a narrow window holds
// the sidebar under its saved width so the page keeps 600 DIPs, and a wide
// one gives the saved width back.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground: the drags are posted to the sidebar's
// window and the window is placed without activating it.

import { readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  children,
  finish,
  inBackground,
  profileDir,
  ps,
  readLog,
  record,
  rectOf,
  sharedOverlayRequested,
  sharedRegion,
  sleep,
  stopTree,
  topLevel,
  waitFor,
  watchForeground,
} from "./accept";

const profile = profileDir("engine-sidebar-wide", "check");
rmSync(profile, { recursive: true, force: true });
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });
const layoutFile = join(profile, "Default", "jaal-sidebar.json");

const titles = ["", "x", "xy", "xyz"].map((lead) => `${lead}${"a😀".repeat(90)}`);
const urls = titles.map((title) => `data:text/html;charset=utf-8,<title>${encodeURIComponent(title)}</title>`);
const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: urls.join("|"), JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
});
const foreground = watchForeground(browser.pid, "sidebar wide");
const alive = () => browser.exitCode === null;
const saved = () => {
  try {
    return (JSON.parse(readFileSync(layoutFile, "utf8")) as { sidebar_width?: number }).sidebar_width;
  } catch {
    return undefined;
  }
};

try {
  const scale = Number((await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  const px = (v: number) => Math.round(v * scale);
  // Wide enough for the widest sidebar beside a 600 DIP page, whatever
  // size the runner opened the window at.
  ps("place", main.hwnd, 40, 40, px(1300), px(860));
  await waitFor("the titles", 30_000, () => (readLog(log).match(/a😀a😀/g) ?? []).length >= titles.length);
  await sleep(1500);
  const find = () => sharedOverlayRequested()
    ? sharedRegion(main.hwnd, log, "sidebar") : children(main.hwnd)
      .filter((c) => c.visible && c.className === "Zed::Window")
      .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0];
  await waitFor("the sidebar", 5_000, find);
  const width = () => {
    const found = find();
    return found ? Math.round((found.rect.right - found.rect.left) / scale) : 0;
  };

  // Wider in steps, each drag starting at the edge where the last ended:
  // every step measures each title under a wider width than before.
  let edge = 233;
  for (const step of [30, 30, 60, 60, 80]) {
    ps("postdrag", find()!.hwnd, px(edge), px(400), px(edge + step), px(400));
    await waitFor("the new width", 5_000, () => !alive() || width() >= Math.min(edge + step, 480) - 4).catch(() => false);
    if (!alive()) break;
    edge = width() - 3;
  }
  record(
    "sidebar wide: dragging the sidebar wider over emoji titles keeps the browser running",
    alive(),
    alive() ? `sidebar ${width()} DIPs` : `the browser exited with code ${browser.exitCode}`,
  );
  await waitFor("the saved width", 5_000, () => saved() === 480).catch(() => false);
  record(
    "sidebar wide: the drag stops at 480 DIPs in a wide window",
    alive() && width() === 480 && saved() === 480,
    `sidebar ${width()} DIPs, saved ${saved()}`,
  );
  ps("print", main.hwnd, join(profile, "..", "wide.png"));

  if (alive()) {
    // A 900 DIP client leaves 900 - 600 - 8 DIPs for the sidebar.
    const outer = rectOf(ps("rect", main.hwnd));
    const client = rectOf(ps("client", main.hwnd));
    ps("place", main.hwnd, 40, 40, px(900) + (outer.right - outer.left) - (client.right - client.left), px(860));
    const narrow = await waitFor("the narrow sidebar", 5_000, () => width() === 292).catch(() => false);
    record(
      "sidebar wide: a narrow window holds the sidebar to what leaves the page 600 DIPs",
      narrow === true && saved() === 480,
      `sidebar ${width()} DIPs in a 900 DIP window, saved ${saved()}`,
    );
    ps("print", main.hwnd, join(profile, "..", "narrow.png"));
    ps("place", main.hwnd, 40, 40, px(1300), px(860));
    const back = await waitFor("the saved width again", 5_000, () => width() === 480).catch(() => false);
    record("sidebar wide: a wide window gives the saved width back", back === true, `sidebar ${width()} DIPs`);
  }
} catch (error) {
  record("sidebar wide", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
}
foreground();
process.exit(finish());
