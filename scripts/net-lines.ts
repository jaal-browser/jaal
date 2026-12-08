const [base = "origin/main"] = process.argv.slice(2);

const git = (...args: string[]) => {
  const run = Bun.spawnSync(["git", ...args]);
  if (run.exitCode !== 0) throw new Error(`git ${args.join(" ")}: ${run.stderr.toString().trim()}`);
  return run.stdout.toString().trim();
};

const from = git("merge-base", base, "HEAD");
const areas = new Map<string, { added: number; removed: number }>();
for (const row of git("diff", "--numstat", "--no-renames", from, "HEAD").split("\n").filter(Boolean)) {
  const [added, removed, path] = row.split("\t");
  if (added === "-" || !path) continue;
  const area = path.startsWith("crates/") || path.startsWith("engine/") ? path.split("/").slice(0, 2).join("/") : path.split("/")[0]!;
  const total = areas.get(area) ?? { added: 0, removed: 0 };
  total.added += Number(added);
  total.removed += Number(removed);
  areas.set(area, total);
}

const signed = (n: number) => (n > 0 ? `+${n}` : String(n));
const rows = [...areas].sort(([a], [b]) => a.localeCompare(b));
const net = rows.reduce((sum, [, { added, removed }]) => sum + added - removed, 0);
console.log(`### Net lines: ${signed(net)}\n\n| Area | Added | Removed | Net |\n|---|---:|---:|---:|`);
for (const [area, { added, removed }] of rows) console.log(`| ${area} | ${added} | ${removed} | ${signed(added - removed)} |`);
