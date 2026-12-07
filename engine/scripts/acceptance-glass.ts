// Foreground-only pixel check. Run on a free desktop with transparency
// effects enabled and the updated engine and UI installed together.
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import {
  children, finish, launch, menuPopup, pixel, profileDir, ps, readLog, record, rectOf, sleep,
  stopTree, topLevel, waitFor,
} from "./accept";
import { REPO } from "./lib";
import { writeLook } from "./polish-fixture";

const results = join(REPO, "target", "acceptance", "glass");
mkdirSync(results, { recursive: true });
const forms = `
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$area = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$background = New-Object System.Windows.Forms.Form
$background.FormBorderStyle = 'None'
$background.StartPosition = 'Manual'
$background.Bounds = $area
$background.BackColor = [System.Drawing.Color]::Magenta
$other = New-Object System.Windows.Forms.Form
$other.StartPosition = 'Manual'
$other.Text = 'Glass focus fixture'
$other.Bounds = [System.Drawing.Rectangle]::new($area.Right - 145, $area.Top + 16, 140, 100)
$background.Add_Shown({ $other.Show() })
[System.Windows.Forms.Application]::Run($background)
`;
const fixture = Bun.spawn([
  "powershell", "-NoProfile", "-NonInteractive", "-STA", "-EncodedCommand",
  Buffer.from(forms, "utf16le").toString("base64"),
], { stdout: "ignore", stderr: "inherit" });

function medianSidebar(hwnd: string) {
  const client = rectOf(ps("client", hwnd));
  // A clear strip below the lists and above the footer, clear of the page shadow.
  const x = client.left + 55;
  const y = Math.round(client.top + (client.bottom - client.top) * 0.65);
  const samples = [-8, -4, 0, 4, 8].map(offset => pixel(x + offset, y));
  return [0, 1, 2].map(channel => samples.map(sample => sample[channel]).sort((a, b) => a - b)[2]);
}

function magenta([r, g, b]: number[]) {
  const max = Math.max(r, g, b);
  const delta = max - Math.min(r, g, b);
  const saturation = max ? delta / max : 0;
  const hue = delta
    ? (360 + 60 * (max === r ? (g - b) / delta : max === g ? 2 + (b - r) / delta : 4 + (r - g) / delta)) % 360
    : 0;
  return { ok: saturation >= 0.25 && Math.abs(hue - 300) <= 30, saturation, hue };
}

async function check(mode: "light" | "dark", opacity: 0 | 1, background: string, other: string) {
  const profile = profileDir("acceptance-glass", `${mode}-${opacity}`);
  writeLook(profile, mode, opacity);
  const log = join(results, `${mode}-${opacity}.log`);
  const browser = launch(profile, { JAAL_UI_LOG: log, JAAL_UI_URL: "about:blank" });
  try {
    const main = await waitFor("the browser", 20_000, () => topLevel(browser.pid).find(window => window.owner === "0"));
    const area = rectOf(ps("rect", background));
    ps("place", main.hwnd, area.left + 70, area.top + 60, Math.min(850, area.right - area.left - 240), Math.min(650, area.bottom - area.top - 100));
    ps("front", main.hwnd);
    await waitFor("jaal takes the foreground", 5_000, () => ps("foreground").trim() === main.hwnd);
    await sleep(650);
    const active = medianSidebar(main.hwnd);
    if (opacity === 0) {
      const focused = magenta(active);
      record(`${mode}: active Glass has the magenta backdrop`, focused.ok, JSON.stringify({ active, ...focused }));
      ps("shot", main.hwnd, join(results, `${mode}-active.png`));
      ps("front", other);
      await waitFor("the other window is active", 5_000, () => ps("foreground").trim() === other);
      await sleep(550);
      const inactive = medianSidebar(main.hwnd);
      const unfocused = magenta(inactive);
      record(`${mode}: inactive Glass keeps the magenta backdrop`, unfocused.ok, JSON.stringify({ inactive, ...unfocused }));
      ps("shot", main.hwnd, join(results, `${mode}-inactive.png`));
      ps("front", main.hwnd);
      await waitFor("jaal takes focus again", 5_000, () => ps("foreground").trim() === main.hwnd);
      const scale = Number((await waitFor("browser scale", 5_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
      const px = (dip: number) => Math.round(dip * scale);
      const sidebar = await waitFor("sidebar", 5_000, () => children(main.hwnd).find(w => w.visible && w.className === "Zed::Window"));
      const before = join(results, `${mode}-menu-background.png`);
      const capture = join(results, `${mode}-menu-frame.png`);
      ps("shot", main.hwnd, before);
      ps("postright", sidebar.hwnd, px(100), px(192));
      const menu = await waitFor("tab menu", 5_000, () => menuPopup(main.hwnd));
      await sleep(180);
      ps("postmove", menu.hwnd, px(55), px(112));
      const submenu = await waitFor("Later submenu", 5_000, () => menuPopup(main.hwnd, menu.hwnd));
      await sleep(180);
      ps("shot", main.hwnd, capture);
      const frame = rectOf(ps("rect", main.hwnd));
      const colorsAt = (x: number, y: number) =>
        [before, capture].map(file => ps("pngpixel", file, x - frame.left, y - frame.top).trim().split(/\s+/).map(Number));
      for (const [name, { rect }] of [["root", menu], ["submenu", submenu]] as const) {
        const corners = [rect.left, rect.right - 1].flatMap(x =>
          [rect.top, rect.bottom - 1].map(y => colorsAt(x, y)),
        );
        const clear = corners.every(([background, open]) =>
          Math.max(...open) > 10 &&
          background.every((channel, index) => Math.abs(channel - open[index]) <= 42)
        );
        record(`${mode}: the ${name} corners show the background`, clear, JSON.stringify(corners));
        const [unshaded, shaded] = colorsAt(Math.floor((rect.left + rect.right) / 2), rect.bottom + 2);
        const drop = unshaded.reduce((sum, channel, index) => sum + channel - shaded[index], 0);
        record(`${mode}: the ${name} casts a shadow`, drop >= 9, JSON.stringify({ unshaded, shaded }));
      }
      ps("front", other);
      await waitFor("another window takes focus", 5_000, () => ps("foreground").trim() === other);
      await waitFor("both menus close on deactivation", 5_000, () => !menuPopup(main.hwnd));
      record(`${mode}: deactivation dismisses both menus`, true, "the foreground moved to the fixture");
    } else {
      // The fixture uses a neutral dot and no grain. For neutral OKLCH the
      // linear RGB channels are all L^3. Convert that value to sRGB.
      const linear = (mode === "dark" ? 0.27 : 0.93) ** 3;
      const gray = Math.round(255 * (1.055 * linear ** (1 / 2.4) - 0.055));
      record(`${mode}: Solid matches the space paint`, active.every(channel => Math.abs(channel - gray) <= 3), `expected ${gray}, sampled ${active}`);
    }
  } finally {
    stopTree(browser.pid);
    await browser.exited;
  }
}

try {
  const [background, other] = await waitFor("both backdrop fixtures", 10_000, () => {
    const windows = topLevel(fixture.pid).sort((a, b) => (b.rect.right - b.rect.left) - (a.rect.right - a.rect.left));
    return windows.length === 2 ? windows : undefined;
  });
  for (const mode of ["light", "dark"] as const) {
    await check(mode, 0, background.hwnd, other.hwnd);
    await check(mode, 1, background.hwnd, other.hwnd);
  }
} catch (error) {
  record("Glass acceptance", false, String(error));
} finally {
  stopTree(fixture.pid);
  await fixture.exited;
}
process.exit(finish());
