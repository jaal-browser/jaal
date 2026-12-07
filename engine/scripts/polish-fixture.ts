import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export function writeLook(profile: string, mode: "light" | "dark", opacity: number, sidebarRight = false, hue = 0) {
  const directory = join(profile, "Default");
  mkdirSync(directory, { recursive: true });
  writeFileSync(join(directory, "jaal-sidebar.json"), JSON.stringify({
    version: 1,
    next_id: 2,
    favorites: [],
    spaces: [{ id: 1, name: "Personal", icon: "planet:ring", look: { colors: [[hue, 1]], mode, opacity, grain: 0 }, pinned: [] }],
    active_space: 1,
    tabs: [],
    sidebar_right: sidebarRight,
  }));
}
