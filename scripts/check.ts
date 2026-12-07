import { heavyJob } from "../engine/scripts/heavy";

await heavyJob();

const env = { ...process.env };
for (const script of ["lint", "test", "test:mock"]) {
  const check = Bun.spawn([process.execPath, "run", script], { env, stdout: "inherit", stderr: "inherit" });
  const code = await check.exited;
  if (code !== 0) process.exit(code);
}
