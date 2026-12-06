import { appendFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export type Sample = { minute: number; browserMiB: number; treeMiB: number };
type Entry = { time: string; check: string; result: string; detail: string };

const escape = (text: string) => text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");

export class DailyReport {
  readonly samples: Sample[] = [];
  private entries: Entry[] = [];
  private shots: { name: string; png: string }[] = [];

  constructor(readonly directory: string) {}

  log(check: string, result: string, detail: string) {
    const entry = { time: new Date().toISOString(), check, result, detail };
    this.entries.push(entry);
    appendFileSync(join(this.directory, "timeline.jsonl"), JSON.stringify(entry) + "\n");
  }

  screenshot(name: string, png: string) {
    this.shots.push({ name, png });
    writeFileSync(join(this.directory, `${name}.png`), Buffer.from(png, "base64"));
  }

  write() {
    const graph = this.chart();
    const timeline = this.entries.map(({ time, check, result, detail }) =>
      `<tr><td>${escape(time)}</td><td>${escape(result)}</td><td>${escape(check)}</td><td>${escape(detail)}</td></tr>`,
    ).join("\n");
    const shots = this.shots.map(({ name, png }) =>
      `<figure><img src="data:image/png;base64,${png}" alt="${escape(name)}"><figcaption>${escape(name)}</figcaption></figure>`,
    ).join("\n");
    const path = join(this.directory, "report.html");
    writeFileSync(path, `<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>jaal daily check</title>
<style>
body { max-width: 74rem; margin: 2rem auto; padding: 0 1rem; font: 1rem system-ui; color: #17232c; background: #fff; }
svg, img { max-width: 100%; height: auto; }
table { border-collapse: collapse; width: 100%; }
th, td { padding: .45rem .65rem; text-align: left; vertical-align: top; border-bottom: 1px solid #d6dce0; overflow-wrap: anywhere; }
th:first-child, td:first-child { white-space: nowrap; font-variant-numeric: tabular-nums; }
figure { margin: 1rem 0; }
</style>
<h1>jaal daily check</h1>
<h2>Private working set</h2>
${graph}
<h2>Timeline</h2>
<table><thead><tr><th>UTC</th><th>Result</th><th>Check</th><th>Detail</th></tr></thead><tbody>${timeline}</tbody></table>
<h2>Site screenshots</h2>
${shots}</html>`);
    return path;
  }

  private chart() {
    if (!this.samples.length) return "<p>No memory samples were collected.</p>";
    const max = Math.max(512, Math.ceil(Math.max(...this.samples.map((sample) => sample.treeMiB)) / 512) * 512);
    const x = (minute: number) => 78 + minute * 22;
    const y = (mib: number) => 256 - (mib / max) * 212;
    const series = (field: "browserMiB" | "treeMiB", color: string) => {
      const points = this.samples.map((s) => `${x(s.minute)},${y(s[field])}`).join(" ");
      const dots = this.samples.map((s) =>
        `<circle cx="${x(s.minute)}" cy="${y(s[field])}" r="2.5"><title>Minute ${s.minute}, ${s[field].toFixed(1)} MiB</title></circle>`,
      ).join("");
      return `<g fill="${color}"><polyline fill="none" stroke="${color}" stroke-width="2" points="${points}"/>${dots}</g>`;
    };
    const levels = [0, max / 4, max / 2, max * 3 / 4, max];
    return `<svg viewBox="0 0 780 310" role="img" aria-label="Browser and process-tree private working set by minute">
  <text x="78" y="21" fill="#40505c">MiB</text>
  <text x="315" y="21" fill="#1b5da7">Browser process</text>
  <text x="484" y="21" fill="#127255">Browser and child processes</text>
  ${levels.map((value) => `<path d="M78 ${y(value)}H738" stroke="#d6dce0"/><text x="67" y="${y(value) + 4}" text-anchor="end">${value}</text>`).join("")}
  ${[0, 5, 10, 15, 20, 25, 30].map((minute) => `<text x="${x(minute)}" y="277" text-anchor="middle">${minute}</text>`).join("")}
  <text x="408" y="301" text-anchor="middle">Minutes into the soak</text>
  ${series("browserMiB", "#1b5da7")}
  ${series("treeMiB", "#127255")}
</svg>`;
  }
}
