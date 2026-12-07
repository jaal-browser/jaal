import { join } from "node:path";
import { run } from "./lib";

export function grantSandboxAccess(directory: string, runCommand: typeof run = run) {
  // Match the Chrome and LPAC file capabilities in install-app.ps1.
  const chromeFiles = "*S-1-15-3-1024-3424233489-972189580-2057154623-747635277-1604371224-316187997-3786583170-1043257646:(OI)(CI)(RX)";
  const lpacFiles = "*S-1-15-3-1024-2302894289-466761758-1166120688-1039016420-2430351297-4240214049-4028510897-3317428798:(OI)(CI)(RX)";
  const icacls = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "icacls.exe");
  runCommand([icacls, directory, "/grant:r", chromeFiles, lpacFiles, "/Q"], directory);
}
