// Secrets for the user's MCP servers: header and variable values and OAuth
// tokens. They live in Windows Credential Manager, never in settings.json.
// Settings writes them through `jaal-ai secret`; threads read them at start.

export interface SecretStore {
  get(key: string): string | undefined;
  set(key: string, value: string): void;
  delete(key: string): void;
}

/** A process-local store for tests and other platforms. */
export function memoryStore(seed: Record<string, string> = {}): SecretStore {
  const values = new Map(Object.entries(seed));
  return {
    get: (key) => values.get(key),
    set: (key, value) => void values.set(key, value),
    delete: (key) => void values.delete(key),
  };
}

// CRED_MAX_CREDENTIAL_BLOB_SIZE is 2,560 bytes; OAuth tokens run past it, so
// a value is stored as numbered parts and the first names how many there are.
const PART = 2_048;

export function split(value: string): string[] {
  const bytes = new TextEncoder().encode(value);
  const parts: string[] = [];
  let start = 0;
  do {
    let end = Math.min(start + PART, bytes.length);
    // Never cut inside a UTF-8 sequence.
    while (end < bytes.length && (bytes[end]! & 0xc0) === 0x80) end--;
    parts.push(new TextDecoder().decode(bytes.slice(start, end)));
    start = end;
  } while (start < bytes.length);
  return parts;
}

/** Wraps a store of small values so long ones fit, as `count\npart` plus `key#2`… */
export function chunked(raw: SecretStore): SecretStore {
  const count = (key: string) => {
    const head = raw.get(key);
    const match = head?.match(/^(\d+)\n/);
    return { head, parts: match ? Number(match[1]) : 0 };
  };
  const store: SecretStore = {
    get(key) {
      const { head, parts } = count(key);
      if (head === undefined || parts === 0) return undefined;
      const rest = Array.from({ length: parts - 1 }, (_, index) => raw.get(`${key}#${index + 2}`));
      if (rest.some((part) => part === undefined)) return undefined;
      return head.slice(head.indexOf("\n") + 1) + rest.join("");
    },
    set(key, value) {
      store.delete(key);
      const parts = split(value);
      parts.forEach((part, index) => raw.set(index ? `${key}#${index + 1}` : key, index ? part : `${parts.length}\n${part}`));
    },
    delete(key) {
      const { parts } = count(key);
      for (let index = 2; index <= parts; index++) raw.delete(`${key}#${index}`);
      raw.delete(key);
    },
  };
  return store;
}

const TARGET = "jaal-ai/";

/** Generic credentials named `jaal-ai/<key>`, for the signed-in user only. */
async function windowsStore(): Promise<SecretStore> {
  const { dlopen, FFIType, ptr, toArrayBuffer, read } = await import("bun:ffi");
  const lib = dlopen("advapi32.dll", {
    CredReadW: { args: [FFIType.ptr, FFIType.u32, FFIType.u32, FFIType.ptr], returns: FFIType.i32 },
    CredWriteW: { args: [FFIType.ptr, FFIType.u32], returns: FFIType.i32 },
    CredDeleteW: { args: [FFIType.ptr, FFIType.u32, FFIType.u32], returns: FFIType.i32 },
    CredFree: { args: [FFIType.ptr], returns: FFIType.void },
  });
  const GENERIC = 1;
  const PERSIST_LOCAL_MACHINE = 2;
  const wide = (text: string) => Buffer.from(text + "\0", "utf16le");
  return {
    get(key) {
      const target = wide(TARGET + key);
      const out = new BigUint64Array(1);
      if (!lib.symbols.CredReadW(ptr(target), GENERIC, 0, ptr(out))) return undefined;
      const credential = Number(out[0]);
      try {
        // CREDENTIALW on x64: CredentialBlobSize at 32, CredentialBlob at 40.
        const size = read.u32(credential as never, 32);
        const blob = read.ptr(credential as never, 40);
        return size ? new TextDecoder().decode(new Uint8Array(toArrayBuffer(blob as never, 0, size))) : "";
      } finally {
        lib.symbols.CredFree(credential as never);
      }
    },
    set(key, value) {
      const target = wide(TARGET + key);
      const blob = Buffer.from(new TextEncoder().encode(value));
      if (blob.length > 2_560) throw new Error("A secret part is too long for Credential Manager");
      const user = wide("jaal");
      const credential = Buffer.alloc(80);
      credential.writeUInt32LE(GENERIC, 4);
      credential.writeBigUInt64LE(BigInt(ptr(target)), 8);
      credential.writeUInt32LE(blob.length, 32);
      if (blob.length) credential.writeBigUInt64LE(BigInt(ptr(blob)), 40);
      credential.writeUInt32LE(PERSIST_LOCAL_MACHINE, 48);
      credential.writeBigUInt64LE(BigInt(ptr(user)), 72);
      if (!lib.symbols.CredWriteW(ptr(credential), 0)) throw new Error("Couldn't save to Windows Credential Manager");
    },
    delete(key) {
      lib.symbols.CredDeleteW(ptr(wide(TARGET + key)), GENERIC, 0);
    },
  };
}

/** Keys under one user data folder, so a test profile never reads or clears the developer's own. */
export function scoped(store: SecretStore, userData: string): SecretStore {
  const prefix = new Bun.CryptoHasher("sha256").update(userData.toLowerCase()).digest("hex").slice(0, 12) + "/";
  return {
    get: (key) => store.get(prefix + key),
    set: (key, value) => store.set(prefix + key, value),
    delete: (key) => store.delete(prefix + key),
  };
}

let shared: SecretStore | undefined;

/** The store for one user data folder: Credential Manager on Windows, memory elsewhere. */
export async function secretStore(userData: string): Promise<SecretStore> {
  shared ??= chunked(process.platform === "win32" ? await windowsStore() : memoryStore());
  return scoped(shared, userData);
}
