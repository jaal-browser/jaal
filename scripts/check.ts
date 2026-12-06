import { availableParallelism, freemem } from "node:os";

const env = { ...process.env };
if (process.platform === "win32") {
  const gib = 1024 ** 3;
  const byMemory = Math.max(1, Math.floor((freemem() - 2 * gib) / gib));
  env.CARGO_BUILD_JOBS ??= String(Math.min(4, Math.max(1, availableParallelism() - 2), byMemory));
  const priority = Bun.spawnSync([
    "powershell", "-NoProfile", "-NonInteractive", "-Command",
    `(Get-Process -Id ${process.pid}).PriorityClass = 'Idle'`,
  ], { stdout: "inherit", stderr: "inherit" });
  if (priority.exitCode !== 0) process.exit(priority.exitCode);
}

for (const script of ["lint", "test", "test:mock"]) {
  const check = Bun.spawn([process.execPath, "run", script], { env, stdout: "inherit", stderr: "inherit" });
  const code = await check.exited;
  if (code !== 0) process.exit(code);
}
