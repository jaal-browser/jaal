// `bun engine/scripts/acceptance-glass.ts`: the window's glass against the
// real engine on Windows, with transparency effects on in Windows settings.
// Needs the engine from build.ts and the release UI from `bun run ui`.
//
// It fills the work area with a magenta window, puts jaal over it and reads
// screen pixels in the sidebar: a blurred backdrop is composed by DWM and
// never reaches a window capture, so this run takes the foreground for about
// half a minute. Screenshots and logs go to target/acceptance/glass/.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { finish, launch, pixel, profileDir, ps, record, rectOf, sleep, stopTree, topLevel, waitFor } from "./accept";
import { REPO } from "./lib";

type Mode = "light" | "dark";

const results = join(REPO, "target", "acceptance", "glass");
mkdirSync(results, { recursive: true });

// A space with no color at the pad's very bottom and no grain, so Solid is a
// flat color the check can predict.
function writeLook(profile: string, mode: Mode, opacity: number) {
  const directory = join(profile, "Default");
  mkdirSync(directory, { recursive: true });
  writeFileSync(join(directory, "jaal-sidebar.json"), JSON.stringify({
    version: 1,
    next_id: 2,
    favorites: [],
    spaces: [{ id: 1, name: "Personal", icon: "planet:ring", look: { colors: [[0, 1]], mode, opacity, grain: 0 }, pinned: [] }],
    active_space: 1,
    tabs: [],
    sidebar_right: false,
  }));
}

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

// The median of five pixels in the empty sidebar below its lists.
function sidebarColor(hwnd: string): number[] {
  const client = rectOf(ps("client", hwnd));
  const x = client.left + 55;
  // At 200% scaling the active tab reaches 416 physical pixels. Stay
  // below its shadow and above the space switcher at the foot.
  const y = Math.round(client.top + (client.bottom - client.top) * 0.76);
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
  return { ok: saturation >= 0.25 && Math.abs(hue - 300) <= 30, saturation: saturation.toFixed(2), hue: hue.toFixed(0) };
}

// For a neutral OKLCH color the linear channels are all L cubed. The pad's
// bottom is look.rs's darkest dark chrome and lightest light chrome.
function solidGrey(mode: Mode): number {
  const linear = (mode === "dark" ? 0.1 : 0.99) ** 3;
  return Math.round(255 * (1.055 * linear ** (1 / 2.4) - 0.055));
}

async function check(mode: Mode, opacity: 0 | 1, background: string, other: string) {
  const profile = profileDir("acceptance-glass", `${mode}-${opacity}`);
  writeLook(profile, mode, opacity);
  const browser = launch(profile, { JAAL_UI_LOG: join(results, `${mode}-${opacity}.log`), JAAL_UI_URL: "about:blank" });
  try {
    const main = await waitFor("the browser", 20_000, () => topLevel(browser.pid).find(window => window.owner === "0"));
    const area = rectOf(ps("rect", background));
    ps("place", main.hwnd, area.left + 70, area.top + 60, Math.min(850, area.right - area.left - 240), Math.min(900, area.bottom - area.top - 100));
    ps("front", main.hwnd);
    await waitFor("jaal takes the foreground", 5_000, () => ps("foreground").trim() === main.hwnd);
    await sleep(650);
    const active = sidebarColor(main.hwnd);
    ps("shot", main.hwnd, join(results, `${mode}-${opacity}-active.png`));
    if (opacity === 1) {
      const grey = solidGrey(mode);
      record(`${mode}: Solid is the pad bottom's ${mode === "dark" ? "black" : "white"}`, active.every(channel => Math.abs(channel - grey) <= 3), `expected ${grey}, sampled ${active}`);
      return;
    }
    const focused = magenta(active);
    record(`${mode}: Glass shows the magenta window behind`, focused.ok, JSON.stringify({ active, ...focused }));
    ps("front", other);
    await waitFor("the other window is active", 5_000, () => ps("foreground").trim() === other);
    await sleep(550);
    const inactive = sidebarColor(main.hwnd);
    const unfocused = magenta(inactive);
    record(`${mode}: Glass stays clear while another window is active`, unfocused.ok, JSON.stringify({ inactive, ...unfocused }));
    ps("shot", main.hwnd, join(results, `${mode}-${opacity}-inactive.png`));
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
