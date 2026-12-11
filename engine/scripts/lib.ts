import { createHash, X509Certificate } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

export const ENGINE = resolve(import.meta.dir, "..");
export const REPO = resolve(ENGINE, "..");

export const ENGINE_ABI_FILE = "jaal-engine-abi.json";

export function readEngineAbi(path: string): { major: number; minor: number } {
  const source = readFileSync(path, "utf8");
  const value = (part: "MAJOR" | "MINOR") => {
    const match = new RegExp(`JAAL_ENGINE_ABI_${part}(?:\\s*:\\s*u32\\s*=|\\s+)\\s*(\\d+)`).exec(source);
    if (!match) throw new Error(`${path} has no JAAL_ENGINE_ABI_${part}`);
    return Number(match[1]);
  };
  return { major: value("MAJOR"), minor: value("MINOR") };
}

export async function hashFile(path: string): Promise<string> {
  const hash = new Bun.CryptoHasher("sha256");
  for await (const chunk of Bun.file(path).stream()) hash.update(chunk);
  return hash.digest("hex");
}

export function chromiumSrc(): string {
  const fromEnv = process.env.JAAL_CHROMIUM_SRC;
  if (fromEnv) return fromEnv;
  return process.platform === "win32" ? "C:\\src\\chromium\\src" : join(homedir(), "chromium", "src");
}

export function lock(): { version: string; commit: string } {
  const text = readFileSync(join(ENGINE, "chromium.lock"), "utf8");
  const value = (key: string) => {
    const match = text.match(new RegExp(`^${key} = "([^"]+)"`, "m"));
    if (!match) throw new Error(`chromium.lock has no ${key}`);
    return match[1];
  };
  return { version: value("version"), commit: value("commit") };
}

export function jaalVersion(): string {
  const version = readFileSync(join(REPO, "VERSION"), "utf8").trim();
  if (!/^\d+\.\d+\.\d+(-(alpha|beta)\.\d+)?$/.test(version)) {
    throw new Error(`VERSION holds "${version}", not MAJOR.MINOR.PATCH with an optional -alpha.N or -beta.N`);
  }
  return version;
}

// The version as people read it: "0.1 Alpha 1", "0.2.1 Beta 3", "1.0".
export function displayVersion(version: string): string {
  const [versionNumber, prerelease] = version.split("-");
  const [major, minor, patch] = versionNumber.split(".");
  const displayNumber = patch === "0" ? `${major}.${minor}` : versionNumber;
  if (!prerelease) return displayNumber;
  const [stage, releaseNumber] = prerelease.split(".");
  return `${displayNumber} ${stage[0].toUpperCase()}${stage.slice(1)} ${releaseNumber}`;
}

// Patch paths relative to engine/patches, in application order.
export function series(): string[] {
  return readFileSync(join(ENGINE, "patches", "series"), "utf8")
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line && !line.startsWith("#"));
}

// Binary patches have no `+++` line and must match byte for byte.
export function patchedFiles(patch: string): { path: string; binary: boolean }[] {
  const text = readFileSync(join(ENGINE, "patches", patch), "utf8");
  return text.split(/^(?=diff --git )/m).flatMap((diff) => {
    const header = /^diff --git a\/\S+ b\/(.+)/.exec(diff);
    return header ? [{ path: header[1].trim(), binary: /^GIT binary patch\r?$/m.test(diff) }] : [];
  });
}

// Windows checkouts may convert LF to CRLF in text files. A lossy decode
// can turn distinct binary bytes into the same replacement character.
export function matchesPatchedFile(want: Buffer, have: Buffer, binary: boolean): boolean {
  if (want.equals(have)) return true;
  if (binary || want.includes(0) || have.includes(0)) return false;
  const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
  try {
    return decoder.decode(want).replaceAll("\r\n", "\n") === decoder.decode(have).replaceAll("\r\n", "\n");
  } catch {
    return false;
  }
}

// Each path's bytes at `commit`, read with one git process. A path the
// commit doesn't have, such as a file a patch creates, is left out.
export function filesAtCommit(src: string, commit: string, paths: string[]): Map<string, Buffer> {
  const r = Bun.spawnSync(["git", "cat-file", "--batch"], {
    cwd: src, stdin: Buffer.from(paths.map((path) => `${commit}:${path}\n`).join("")), stdout: "pipe", stderr: "pipe",
  });
  if (r.exitCode !== 0) throw new Error(`git cat-file failed in ${src}: ${r.stderr.toString()}`);
  const out = r.stdout;
  const files = new Map<string, Buffer>();
  let at = 0;
  for (const path of paths) {
    const end = out.indexOf(10, at);
    const header = out.subarray(at, end).toString();
    at = end + 1;
    const blob = /^[0-9a-f]+ blob (\d+)$/.exec(header);
    if (!blob) continue;
    const size = Number(blob[1]);
    files.set(path, Buffer.from(out.subarray(at, at + size)));
    at += size + 1;
  }
  return files;
}

export function run(cmd: string[], cwd: string, opts: { allowFail?: boolean } = {}) {
  const r = Bun.spawnSync(cmd, { cwd, stdout: "pipe", stderr: "pipe" });
  const out = r.stdout.toString();
  const err = r.stderr.toString();
  if (r.exitCode !== 0 && !opts.allowFail) {
    throw new Error(`${cmd.join(" ")} failed in ${cwd} (exit ${r.exitCode}):\n${err || out}`);
  }
  return { ok: r.exitCode === 0, out, err };
}

// Files jaal copies into the tree: engine/src/<rel> -> <src>/<rel>, and the
// public header into //jaal/public.
export function ownFiles(src: string): { from: string; to: string }[] {
  const files: { from: string; to: string }[] = [];
  const glob = new Bun.Glob("**/*");
  for (const rel of glob.scanSync({ cwd: join(ENGINE, "src"), onlyFiles: true })) {
    files.push({ from: join(ENGINE, "src", rel), to: join(src, rel) });
  }
  for (const rel of glob.scanSync({ cwd: join(ENGINE, "public"), onlyFiles: true })) {
    files.push({ from: join(ENGINE, "public", rel), to: join(src, "jaal", "public", rel) });
  }
  return files;
}

export function checkTreeCommit(src: string) {
  if (!existsSync(join(src, ".git"))) throw new Error(`${src} is not a Chromium checkout`);
  const head = run(["git", "rev-parse", "HEAD"], src).out.trim();
  const want = lock().commit;
  if (head !== want) {
    throw new Error(`${src} is at ${head}, chromium.lock wants ${want} (${lock().version})`);
  }
}

// Tracked files in the checkout that differ from its HEAD commit. Compared
// with HEAD, not the index: a staged edit is still an edit the build compiles.
export function modifiedTrackedFiles(src: string): string[] {
  return run(["git", "diff", "--name-only", "HEAD"], src)
    .out.split("\n")
    .map((l) => l.trim())
    .filter(Boolean);
}

// The files and folders Chrome's installer takes from the Windows build
// folder (chrome/installer/mini_installer/chrome.release). install.ts and
// package.ts copy these; a file the build didn't make is skipped.
export const WINDOWS_APP_FILES = [
  "chrome.exe",
  "chrome_proxy.exe",
  "chrome.dll",
  "chrome_elf.dll",
  "chrome_wer.dll",
  "chrome_pwa_launcher.exe",
  "notification_helper.exe",
  "eventlog_provider.dll",
  "optimization_guide_internal.dll",
  "libLiteRtWebGpuAccelerator.dll",
  "chrome_100_percent.pak",
  "chrome_200_percent.pak",
  "resources.pak",
  "icudtl.dat",
  "v8_context_snapshot.bin",
  "snapshot_blob.bin",
  "d3dcompiler_47.dll",
  "dxcompiler.dll",
  "dxil.dll",
  "libEGL.dll",
  "libGLESv2.dll",
  "vk_swiftshader.dll",
  "vk_swiftshader_icd.json",
  "vulkan-1.dll",
];
export const WINDOWS_APP_FOLDERS = ["locales", "MEIPreload", "PrivacySandboxAttestationsPreloaded"];

/** A one-day certificate for loopback HTTPS fixtures, with the SPKI hash
 * Chromium's --ignore-certificate-errors-spki-list takes. */
export function fixtureCert(dir: string, name: string, hosts: string[]) {
  const git = Bun.spawnSync(["git", "--exec-path"], { stdout: "pipe" });
  const openssl = [
    Bun.which("openssl"),
    resolve(git.stdout.toString().trim(), "..", "..", "..", "usr", "bin", "openssl.exe"),
  ].find((path) => path && existsSync(path));
  if (!openssl) throw new Error("OpenSSL is needed for a loopback HTTPS fixture");
  const certPath = join(dir, `${name}-cert.pem`);
  const keyPath = join(dir, `${name}-key.pem`);
  const made = Bun.spawnSync([
    openssl, "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
    "-subj", `/CN=jaal ${name}`,
    "-addext", `subjectAltName=${hosts.map((host) => `DNS:${host}`).join(",")}`,
    "-keyout", keyPath, "-out", certPath,
  ], { stdout: "ignore", stderr: "pipe" });
  if (made.exitCode !== 0) throw new Error(made.stderr.toString());
  const cert = readFileSync(certPath);
  const spki = new X509Certificate(cert).publicKey.export({ type: "spki", format: "der" });
  return { cert, key: readFileSync(keyPath), fingerprint: createHash("sha256").update(spki).digest("base64") };
}
