// A clean profile must download Widevine through Chromium's component updater
// and expose it to a secure web origin. No license server or account is needed.
import { existsSync } from "node:fs";
import { join } from "node:path";
import { EXE, finish, inBackground, profileDir, record, stopTree, waitFor, watchForeground } from "./accept";

type Probe = { keySystem?: string; error?: string };
const keySystem = "com.widevine.alpha";
const profile = profileDir("engine-drm", "check");
const component = join(profile, "WidevineCdm");
let probe: Probe | undefined;

const html = `<!doctype html><title>Widevine check</title><script type="module">
  for (;;) {
    let result;
    try {
      const access = await navigator.requestMediaKeySystemAccess(${JSON.stringify(keySystem)}, [{
        initDataTypes: ["cenc"],
        audioCapabilities: [{ contentType: 'audio/mp4; codecs="mp4a.40.2"' }],
      }]);
      await access.createMediaKeys();
      result = { keySystem: access.keySystem };
    } catch (error) {
      result = { error: error.name + ": " + error.message };
    }
    await fetch("/result", { method: "POST", body: JSON.stringify(result) });
    if (result.keySystem) break;
    await new Promise(resolve => setTimeout(resolve, 1000));
  }
</script>`;

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(request) {
    const path = new URL(request.url).pathname;
    if (path === "/result" && request.method === "POST") {
      probe = await request.json() as Probe;
      return new Response(null, { status: 204 });
    }
    if (path === "/") return new Response(html, { headers: { "content-type": "text/html" } });
    return new Response(null, { status: 404 });
  },
});

const started = performance.now();
const cdmFiles = new Bun.Glob("*/_platform_specific/*/widevinecdm.dll");
let download: { version: string; seconds: string } | undefined;
let browser: ReturnType<typeof Bun.spawn> | undefined;
let foreground: (() => void) | undefined;
try {
  if (existsSync(component)) throw new Error("test profile already has Widevine");
  const launched = browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, "--enable-logging=stderr", ...inBackground()], {
    env: { ...process.env, JAAL_UI_URL: server.url.href },
    stdout: "ignore",
    stderr: Bun.file(join(profile, "..", "browser-stderr.log")),
  });
  foreground = watchForeground(launched.pid, "drm");
  // Chromium allows a minute before its first scheduled component update.
  const ready = await waitFor("Widevine download and MediaKeys", 150_000, () => {
    if (launched.exitCode !== null) throw new Error(`browser exited with code ${launched.exitCode}`);
    if (!download && existsSync(component)) {
      const file = cdmFiles.scanSync(component).next().value;
      if (file) download = { version: file.split(/[\\/]/, 1)[0], seconds: ((performance.now() - started) / 1000).toFixed(1) };
    }
    return probe?.keySystem === keySystem && download;
  });
  const seconds = ((performance.now() - started) / 1000).toFixed(1);
  record("drm", true, `Widevine ${ready.version} arrived ${ready.seconds}s after launch and MediaKeys was ready after ${seconds}s`);
} catch (error) {
  const last = probe?.error ?? probe?.keySystem ?? "no EME result received";
  const installed = download ? `Widevine ${download.version} arrived after ${download.seconds}s` : "no Widevine download observed";
  record("drm", false, `${error instanceof Error ? error.message : error}. ${installed}. Last probe: ${last}`);
} finally {
  if (browser?.exitCode === null) stopTree(browser.pid);
  await browser?.exited;
  server.stop(true);
}
foreground?.();
process.exit(finish());
