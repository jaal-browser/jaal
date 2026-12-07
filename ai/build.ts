import { join } from "node:path";

const code = await Bun.spawn([process.execPath, "build", "--compile",
  join(import.meta.dir, "main.ts"), "--outfile",
  process.argv[2] ?? join(import.meta.dir, "../target/release/jaal-ai.exe"),
], { stdout: "inherit", stderr: "inherit" }).exited;
process.exit(code);
