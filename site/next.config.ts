import type { NextConfig } from "next";

const config: NextConfig = {
  // The repo root has its own bun.lock (for the engine scripts). Without this, Next picks
  // the root as the workspace and warns about two lockfiles.
  turbopack: { root: __dirname },
};

export default config;
