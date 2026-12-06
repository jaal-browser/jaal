import { dlopen, FFIType, ptr, toArrayBuffer } from "bun:ffi";
import { createHash, randomUUID, X509Certificate } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { chromiumSrc } from "./lib";

// Firefox and Zen passwords --------------------------------------------------
//
// A Firefox profile keeps its logins in logins.json, each username and
// password encrypted with a key in key4.db. The fixtures are made with
// Firefox's own NSS library (nss3.dll from an installed Zen or Firefox: its
// program folder, never a profile), the way Firefox itself saves a login.

/// The program folder of an installed Zen or Firefox, which holds nss3.dll:
/// JAAL_NSS_DIR, else their App Paths entries.
export function nssDir(): string {
  const candidates = [process.env.JAAL_NSS_DIR];
  for (const exe of ["zen.exe", "firefox.exe"]) {
    for (const root of ["HKCU", "HKLM"]) {
      const key = `${root}\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\${exe}`;
      const r = Bun.spawnSync(["reg", "query", key, "/v", "Path"], { stdout: "pipe", stderr: "ignore" });
      const path = r.stdout.toString().match(/Path\s+REG_\w+\s+(.+)/)?.[1]?.trim();
      if (path) candidates.push(path);
    }
  }
  const found = candidates.find((dir) => dir && existsSync(join(dir, "nss3.dll")));
  if (!found) throw new Error("the password fixtures need Zen or Firefox installed (its nss3.dll), or JAAL_NSS_DIR");
  return found;
}

const nssCalls = {
  NSS_InitReadWrite: { args: [FFIType.ptr], returns: FFIType.i32 },
  NSS_Shutdown: { args: [], returns: FFIType.i32 },
  PK11_GetInternalKeySlot: { args: [], returns: FFIType.ptr },
  PK11_FreeSlot: { args: [FFIType.ptr], returns: FFIType.void },
  PK11_NeedUserInit: { args: [FFIType.ptr], returns: FFIType.i32 },
  PK11_InitPin: { args: [FFIType.ptr, FFIType.ptr, FFIType.ptr], returns: FFIType.i32 },
  PK11_ChangePW: { args: [FFIType.ptr, FFIType.ptr, FFIType.ptr], returns: FFIType.i32 },
  // Firefox's SecretDecoderRing encrypts with this; nss3.dll doesn't export
  // the older PK11SDR_Encrypt.
  PK11SDR_EncryptWithMechanism: {
    args: [FFIType.ptr, FFIType.ptr, FFIType.u32, FFIType.ptr, FFIType.ptr, FFIType.ptr],
    returns: FFIType.i32,
  },
  SECITEM_FreeItem: { args: [FFIType.ptr, FFIType.i32], returns: FFIType.void },
  PORT_GetError: { args: [], returns: FFIType.i32 },
} as const;
let nss: ReturnType<typeof dlopen<typeof nssCalls>>["symbols"] | undefined;

function loadNss(dir: string) {
  // nss3.dll loads mozglue.dll from its own folder.
  const kernel = dlopen("kernel32.dll", { SetDllDirectoryW: { args: [FFIType.ptr], returns: FFIType.i32 } });
  kernel.symbols.SetDllDirectoryW(ptr(Buffer.from(`${dir}\0`, "utf16le")));
  try {
    return dlopen(join(dir, "nss3.dll"), nssCalls).symbols;
  } finally {
    kernel.symbols.SetDllDirectoryW(null);
  }
}

export type FirefoxLogin = { origin: string; username: string; password: string };

/// Writes key4.db, cert9.db, logins.json and compatibility.ini into a Firefox
/// profile folder. With `primaryPassword`, the keys are locked with it, as
/// Firefox's "Use a Primary Password" does.
export function writeFirefoxLogins(profile: string, dir: string, logins: FirefoxLogin[], primaryPassword?: string) {
  const calls = (nss ??= loadNss(dir));
  mkdirSync(profile, { recursive: true });
  const text = (value: string) => Buffer.from(`${value}\0`);
  const ok = (what: string, status: number) => {
    if (status !== 0) throw new Error(`${what} failed: NSS error ${calls.PORT_GetError()}`);
  };
  // SECItem: { type: u32, data: u8*, len: u32 }, 24 bytes on x64.
  const item = (data?: Buffer) => {
    const out = Buffer.alloc(24);
    if (data) {
      out.writeBigUInt64LE(BigInt(ptr(data)), 8);
      out.writeUInt32LE(data.length, 16);
    }
    return out;
  };
  const CKM_AES_CBC = 0x1082;
  const configDir = text(`sql:${profile}`);
  ok("NSS_InitReadWrite", calls.NSS_InitReadWrite(ptr(configDir)));
  const slot = calls.PK11_GetInternalKeySlot();
  const entries: object[] = [];
  try {
    const empty = text("");
    if (calls.PK11_NeedUserInit(slot)) ok("PK11_InitPin", calls.PK11_InitPin(slot, ptr(empty), ptr(empty)));
    const encrypt = (value: string) => {
      const plain = Buffer.from(value);
      const keyId = item();
      const request = item(plain);
      const reply = item();
      ok("PK11SDR_EncryptWithMechanism", calls.PK11SDR_EncryptWithMechanism(slot, ptr(keyId), CKM_AES_CBC, ptr(request), ptr(reply), null));
      const length = reply.readUInt32LE(16);
      const data = Number(reply.readBigUInt64LE(8));
      const encrypted = Buffer.from(toArrayBuffer(data, 0, length)).toString("base64");
      calls.SECITEM_FreeItem(ptr(reply), 0);
      return encrypted;
    };
    const time = Date.now() - 3_600_000;
    logins.forEach((login, i) =>
      entries.push({
        id: i + 1,
        hostname: login.origin,
        httpRealm: null,
        formSubmitURL: login.origin,
        usernameField: "username",
        passwordField: "password",
        encryptedUsername: encrypt(login.username),
        encryptedPassword: encrypt(login.password),
        guid: `{${randomUUID()}}`,
        encType: 1,
        timeCreated: time,
        timeLastUsed: time,
        timePasswordChanged: time,
        timesUsed: 1,
      }),
    );
    if (primaryPassword) ok("PK11_ChangePW", calls.PK11_ChangePW(slot, ptr(empty), ptr(text(primaryPassword))));
  } finally {
    calls.PK11_FreeSlot(slot);
    calls.NSS_Shutdown();
  }
  writeFileSync(join(profile, "logins.json"), JSON.stringify({
    nextId: logins.length + 1,
    logins: entries,
    potentiallyVulnerablePasswords: [],
    dismissedBreachAlertsByLoginGUID: {},
    version: 3,
  }));
  // Firefox writes where the install that last ran the profile lives; jaal
  // loads nss3.dll from there.
  writeFileSync(
    join(profile, "compatibility.ini"),
    `[Compatibility]\r\nLastVersion=fixture\r\nLastOSABI=WINNT_x86_64-msvc\r\nLastPlatformDir=${dir}\r\nLastAppDir=${join(dir, "browser")}\r\n`,
  );
}

export const zenProfile = "Profiles/zen1.Default (release)";
export const zenSpace = "{cc8aaee5-8cf1-46fc-a02b-0d517ec8bbb0}";
export const zenSecondSpace = "{71809097-d493-4150-9820-5c521ef2372a}";
export const zenToday = "https://today.example/reading";

export function writeZenSession(roaming: string) {
  const tab = (url: string, title: string) => ({ url, title });
  const data = Buffer.from(JSON.stringify({
    spaces: [
      { uuid: zenSpace, name: "Zen Research", icon: "🔬", containerTabId: 0 },
      { uuid: zenSecondSpace, name: "Zen Personal", containerTabId: 0 },
    ],
    tabs: [
      {
        entries: [tab("https://zen-pin.example/", "Page title"), tab("https://ignored.example/", "Forward history")],
        index: 1, pinned: true, zenWorkspace: zenSpace, zenStaticLabel: "Renamed pin",
      },
      { entries: [tab("https://essential.example/", "Inbox")], index: 1, zenEssential: true, pinned: true },
      { entries: [tab(zenToday, "Reading today")], index: 1, zenWorkspace: zenSecondSpace },
      { entries: [tab("about:blank", "Empty")], index: 1, zenIsEmpty: true, zenWorkspace: zenSecondSpace },
    ],
  }));
  // Encode a real LZ4 match for the second URL prefix, then the remaining
  // bytes as literals. This exercises both paths in the importer.
  const prefix = Buffer.from("https://");
  const first = data.indexOf(prefix);
  const second = data.indexOf(prefix, first + 1);
  const header = Buffer.alloc(12);
  header.write("mozLz40\0");
  header.writeUInt32LE(data.length, 8);
  const length = (size: number) => {
    const remaining = size - 15;
    return Buffer.from([...Array(Math.floor(remaining / 255)).fill(255), remaining % 255]);
  };
  const offset = Buffer.alloc(2);
  offset.writeUInt16LE(second - first);
  const tail = data.subarray(second + prefix.length);
  const path = join(roaming, "zen", zenProfile, "zen-sessions.jsonlz4");
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, Buffer.concat([
    header, Buffer.from([0xf4]), length(second), data.subarray(0, second), offset,
    Buffer.from([0xf0]), length(tail.length), tail,
  ]));
  return path;
}

// Chromium's small MV3 test extension has a Web Store publisher
// signature. The mock serves it with Chrome's CRX verification intact.
export const storeExtension = {
  id: "ngjobkbdodapjbbncmagbccommkggmnj",
  name: "Sign-in Screen Test Extension",
};
const storeManifest = {
  name: storeExtension.name,
  version: "3.0",
  manifest_version: 3,
  description: "The extension for manual testing of the extensions installation in the Chrome OS sign-in profile",
  background: { service_worker: "background.js" },
  update_url: "https://clients2.google.com/service/update2/crx",
};
const update = new URL(storeManifest.update_url);
const apiHost = "chromewebstore.googleapis.com";

export function writeStoreExtensions(profile: string) {
  const write = (id: string, version: string, manifest: object) => {
    const directory = join(profile, "Extensions", id, version);
    mkdirSync(directory, { recursive: true });
    writeFileSync(join(directory, "manifest.json"), JSON.stringify(manifest));
    return directory;
  };
  write(storeExtension.id, "1_0", { ...storeManifest, name: "Old name" });
  const latest = write(storeExtension.id, "3.0_0", {
    ...storeManifest, name: "__MSG_title__", default_locale: "en",
  });
  const locale = join(latest, "_locales", "en");
  mkdirSync(locale, { recursive: true });
  writeFileSync(join(locale, "messages.json"), JSON.stringify({ title: { message: storeExtension.name } }));
  write("abcdefghijklmnopabcdefghijklmnop", "1_0", { ...storeManifest, update_url: "https://example.test/update" });
  write("invalid-id", "1_0", storeManifest);
}

export function mockImportStore(root: string) {
  const git = Bun.spawnSync(["git", "--exec-path"], { stdout: "pipe" });
  const openssl = [
    Bun.which("openssl"),
    resolve(git.stdout.toString().trim(), "..", "..", "..", "usr", "bin", "openssl.exe"),
  ].find((path) => path && existsSync(path));
  if (!openssl) throw new Error("OpenSSL is needed for the loopback Web Store fixture");
  const certPath = join(root, "mock-store-cert.pem");
  const keyPath = join(root, "mock-store-key.pem");
  const certResult = Bun.spawnSync([
    openssl, "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
    "-subj", "/CN=jaal import fixture",
    "-addext", `subjectAltName=DNS:${apiHost},DNS:${update.hostname}`,
    "-keyout", keyPath, "-out", certPath,
  ], { stdout: "ignore", stderr: "pipe" });
  if (certResult.exitCode !== 0) throw new Error(certResult.stderr.toString());
  const cert = readFileSync(certPath);
  const key = readFileSync(keyPath);
  const spki = new X509Certificate(cert).publicKey.export({ type: "spki", format: "der" });
  const fingerprint = createHash("sha256").update(spki).digest("base64");
  const crx = readFileSync(join(chromiumSrc(), "chrome", "test", "data", "extensions",
    "signin_screen_manual_test_extension", "extension_signed_by_webstore.crx"));
  // A 1x1 RGBA PNG whose every chunk checksum is right: Chrome's decoder
  // refuses an icon with a bad CRC, and the install stops there.
  const pixel = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==", "base64");
  let downloads = 0;
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    tls: { cert, key },
    fetch(request) {
      const path = new URL(request.url).pathname;
      if (path === `/v2/items/${storeExtension.id}:fetchItemSnippet`) {
        // FetchItemSnippetResponse string fields. Only the manifest needs
        // a two-byte protobuf length.
        const fields = [storeExtension.id, JSON.stringify(storeManifest), storeExtension.name,
          storeManifest.description, `https://${apiHost}/icon.png`];
        const payload = fields.map((value, index) => {
          const bytes = Buffer.from(value);
          const size = bytes.length < 128 ? [bytes.length] : [(bytes.length & 127) | 128, bytes.length >> 7];
          return Buffer.concat([Buffer.from([((index + 1) << 3) | 2, ...size]), bytes]);
        });
        return new Response(Buffer.concat(payload), { headers: { "Content-Type": "application/x-protobuf" } });
      }
      if (path === "/icon.png") return new Response(pixel, { headers: { "Content-Type": "image/png" } });
      if (path === update.pathname && new URL(request.url).searchParams.get("x")?.includes(storeExtension.id)) {
        downloads++;
        return new Response(crx, { headers: { "Content-Type": "application/x-chrome-extension" } });
      }
      return new Response(null, { status: 404 });
    },
  });
  return {
    flags: [
      `--host-resolver-rules=MAP ${apiHost} 127.0.0.1:${server.port}, MAP ${update.hostname} 127.0.0.1:${server.port}`,
      `--ignore-certificate-errors-spki-list=${fingerprint}`,
      "--no-proxy-server",
    ],
    downloads: () => downloads,
    stop: () => server.stop(true),
  };
}
