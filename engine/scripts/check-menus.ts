// Exercises actual owned popup windows without taking the foreground.
import { rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, devToolsFlag, devToolsHttp, finish, inBackground, owned, profileDir,
  ps, readLog, record, rectOf, sleep, stopTree, topLevel, waitFor, watchForeground,
  type Rect,
} from "./accept";
import { DevTools } from "./daily-devtools";
import { writeLook } from "./polish-fixture";

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: () => new Response(
    "<title>Menu fixture</title><script>window.presses=0; addEventListener('mousedown',()=>window.presses++);</script>",
    { headers: { "Content-Type": "text/html" } },
  ),
});
const url = String(server.url);
const within = (r: Rect, a: Rect, m: number) =>
  r.left >= a.left + m && r.right <= a.right - m && r.top >= a.top + m && r.bottom <= a.bottom - m;

async function check(mode: "light" | "dark", right: boolean, narrow: boolean) {
  const label = `${mode}-${right ? "right" : "left"}-${narrow ? "narrow" : "wide"}`;
  const profile = profileDir("engine-menus", label);
  const log = join(profile, "ui.log");
  rmSync(log, { force: true });
  // The mockup uses the Work hue. Keep the fixture's sidebar neutral while
  // using the same themed menu surface as the mockup.
  writeLook(profile, mode, 1, right, 0.7);
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
    env: { ...process.env, JAAL_UI_URL: url, JAAL_UI_LOG: log },
    stdout: "ignore",
    stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, label);
  let devtools: DevTools | undefined;
  try {
    const main = await waitFor("browser window", 15_000, () => topLevel(browser.pid).find(w => w.owner === "0"));
    const scale = Number((await waitFor("scale", 15_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
    const px = (dip: number) => Math.round(dip * scale);
    const area = rectOf(ps("workarea", main.hwnd));
    const width = Math.min(area.right - area.left, px(narrow ? 640 : 1050));
    ps("place", main.hwnd, right ? area.right - width : area.left, area.top, width, Math.min(px(700), area.bottom - area.top));
    const connection = await waitFor("DevTools", 15_000, () => devToolsHttp(profile, "/json/version"));
    devtools = await DevTools.connect(JSON.parse(connection).webSocketDebuggerUrl);
    const tools = devtools;
    const pageList = await waitFor("fixture tab", 15_000, () => {
      const reply = devToolsHttp(profile, "/json/list");
      if (!reply) return undefined;
      return (JSON.parse(reply) as { id: string; url: string; title: string }[])
        .find(page => page.url === url && page.title === "Menu fixture");
    });
    const page = await tools.page(pageList.id);
    const sidebar = () => children(main.hwnd).find(w => w.visible && w.className === "Zed::Window");
    const side = await waitFor("sidebar", 10_000, sidebar);
    const client = rectOf(ps("client", main.hwnd));
    const menuX = (right ? client.right - px(236) : client.left) - side.rect.left + px(190);
    const menus = () => owned(main.hwnd).filter(w => w.className === "Zed::Window");
    const open = async () => {
      ps("postright", side.hwnd, menuX, px(192));
      const popup = await waitFor("root menu", 5_000, () => menus()[0]);
      await sleep(180);
      return popup;
    };
    const root = await open();
    ps("postmove", root.hwnd, px(55), px(112));
    const sub = await waitFor("Later submenu", 5_000, () => menus().find(w => w.hwnd !== root.hwnd));
    const direction = right ? sub.rect.right <= root.rect.left : sub.rect.left >= root.rect.right;
    record(`${label}: menus are separate and stay within the work area`,
      direction && within(root.rect, area, px(8) - 1) && within(sub.rect, area, px(8) - 1),
      JSON.stringify({ root: root.rect, sub: sub.rect, area }),
    );
    await sleep(150);
    const corners = ps("print-menu-layout", main.hwnd, root.hwnd, sub.hwnd, join(profile, `${label}.png`)).trim();
    record(`${label}: both popups expose the background at every corner`, corners === "8 of 8 corners", corners);
    const catcher = await waitFor("full-client click catcher", 5_000, () => {
      const w = sidebar();
      return w && w.rect.right - w.rect.left >= client.right - client.left - 2 ? w : undefined;
    });
    const pageX = Math.floor((client.right - client.left) / 2);
    const pageY = px(55);
    const hit = ps("hittest", catcher.hwnd, pageX, pageY);
    ps("postclick", catcher.hwnd, pageX, pageY);
    await waitFor("outside click closes both menus", 5_000, () => menus().length === 0);
    record(`${label}: the outside press is consumed`, hit.trim() === "1" && await page.evaluate<number>("window.presses") === 0, `hit ${hit}`);
    const reopened = await open();
    record(`${label}: the root popup is reused`, reopened.hwnd === root.hwnd, reopened.hwnd);
    for (const key of ["down", "down", "down", "down", "right"]) ps("postkey", side.hwnd, key);
    const reusedSub = await waitFor("keyboard opens Later", 5_000, () => menus().find(w => w.hwnd !== root.hwnd));
    record(`${label}: the submenu popup is reused`, reusedSub.hwnd === sub.hwnd, reusedSub.hwnd);
    ps("postkey", side.hwnd, "esc");
    await waitFor("first Escape closes only Later", 5_000, () => menus().length === 1);
    ps("postkey", side.hwnd, "esc");
    await waitFor("second Escape closes the root", 5_000, () => menus().length === 0);
    record(`${label}: Escape closes one level at a time`, true, "Later then root");
  } catch (error) {
    record(label, false, String(error));
  } finally {
    devtools?.close();
    stopTree(browser.pid);
    await browser.exited;
    foreground();
  }
}

try {
  for (const mode of ["light", "dark"] as const) {
    await check(mode, false, mode === "light");
    await check(mode, true, mode === "dark");
  }
} finally {
  server.stop(true);
}
process.exit(finish());
