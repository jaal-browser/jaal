import { join } from "node:path";

const install = await Bun.spawn([process.execPath, "install", "--frozen-lockfile"], {
  cwd: join(import.meta.dir, ".."), stdout: "inherit", stderr: "inherit",
}).exited;
if (install !== 0) process.exit(install);

const code = await Bun.spawn([process.execPath, "build", "--compile",
  join(import.meta.dir, "main.ts"), "--outfile",
  process.argv[2] ?? join(import.meta.dir, "../target/release/jaal-ai.exe"),
], { stdout: "inherit", stderr: "inherit" }).exited;
process.exit(code);
