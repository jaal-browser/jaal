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
        initDataTypes: ["webm"],
        audioCapabilities: [{ contentType: 'audio/webm; codecs="opus"' }],
        videoCapabilities: [{ contentType: 'video/webm; codecs="vp9"' }],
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
let browser: ReturnType<typeof Bun.spawn> | undefined;
let foreground: (() => void) | undefined;
try {
  if (existsSync(component)) throw new Error("test profile already has Widevine");
  const launched = browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: { ...process.env, JAAL_UI_URL: server.url.href },
    stdout: "ignore",
    stderr: Bun.file(join(profile, "..", "browser-stderr.log")),
  });
  foreground = watchForeground(launched.pid, "drm");
  // Chromium allows a minute before its first scheduled component update.
  await waitFor("Widevine EME and CDM initialization", 150_000, () => {
    if (launched.exitCode !== null) throw new Error(`browser exited with code ${launched.exitCode}`);
    return probe?.keySystem === keySystem;
  });
  const cdms = [...new Bun.Glob("*/_platform_specific/*/widevinecdm.dll").scanSync(component)];
  if (cdms.length === 0) throw new Error("EME answered but the profile has no downloaded Widevine CDM");
  const seconds = ((performance.now() - started) / 1000).toFixed(1);
  record("drm", true, `downloaded Widevine ${cdms[0].split("/")[0]} and created MediaKeys in ${seconds}s after launch`);
} catch (error) {
  const last = probe?.error ?? "no EME rejection received";
  record("drm", false, `${error instanceof Error ? error.message : error}. Last probe: ${last}`);
} finally {
  if (browser?.exitCode === null) stopTree(browser.pid);
  await browser?.exited;
  server.stop(true);
}
foreground?.();
process.exit(finish());
