import { randomBytes } from "node:crypto";
import { Tiktoken } from "js-tiktoken/lite";
import ranks from "js-tiktoken/ranks/o200k_base";

let encoder: Tiktoken | undefined;
export function tokens(text: string) {
  return (encoder ??= new Tiktoken(ranks)).encode(text, [], []).length;
}

export type Node = {
  ref: string;
  role: string;
  name: string;
  children?: string[];
  value?: unknown;
  [key: string]: unknown;
};

type Tree = { nodes: Node[]; url?: string; tab?: string };
/// One snapshot line as data, for clients that read JSON.
type Entry = { ref: string; role: string; name?: string; depth: number } & Record<string, unknown>;
type PageLine = { ref: string; text: string; entry: Entry };

const containers = new Set([
  "main", "navigation", "banner", "complementary", "contentinfo", "region", "search",
  "list", "listitem", "table", "rowgroup", "row", "grid", "treegrid", "dialog", "alertdialog", "form",
]);
const controls = new Set([
  "button", "link", "textbox", "searchbox", "heading", "checkbox", "radio", "switch",
  "combobox", "listbox", "option", "slider", "spinbutton", "tab", "menuitem",
  "menuitemcheckbox", "menuitemradio", "treeitem", "disclosuretriangle", "scrollbar", "menu",
]);
const tableText = new Set(["cell", "columnheader", "rowheader"]);
const textRoles = new Set(["statictext", "paragraph", ...tableText]);
const editable = new Set(["textbox", "searchbox", "combobox", "spinbutton"]);
const states = ["focused", "checked", "disabled", "selected", "expanded", "readonly", "password"];

function clean(text: string) {
  return text.replace(/[\p{Cc}\p{Cf}\s]+/gu, " ").trim();
}

function clip(text: string, limit: number) {
  const chars = Array.from(text);
  return chars.length <= limit ? text : chars.slice(0, limit - 1).join("") + "…";
}

/// Where a link leads: the path on the page's own site, else host and path.
/// A query can hold a sign-in token or an email, so only "?…" shows for it.
function target(href: string, base?: string) {
  try {
    const url = new URL(href);
    if (url.protocol !== "http:" && url.protocol !== "https:") return url.protocol;
    const local = base !== undefined && URL.canParse(base) && new URL(base).origin === url.origin;
    return clip(clean((local ? "" : url.host) + url.pathname + (url.search && "?…")), 60);
  } catch {
    return undefined;
  }
}

function line(node: Node, depth: number, base?: string): PageLine {
  const role = node.role || "text";
  const label = clean(node.name || "");
  const parts = [node.ref, role];
  const entry: Entry = { ref: node.ref, role, depth: Math.min(depth, 16) };
  if (label) {
    entry.name = clip(label, textRoles.has(role.toLowerCase()) ? 160 : 80);
    parts.push(JSON.stringify(entry.name));
  }
  for (const state of states) {
    if (node[state] === true || node[state] === "true") {
      parts.push(state);
      entry[state] = true;
    }
    if (state === "checked" && node[state] === "mixed") {
      parts.push("checked=mixed");
      entry.checked = "mixed";
    }
  }
  const href = role === "link" && typeof node.url === "string" ? target(node.url, base) : undefined;
  if (href) {
    parts.push("→ " + href);
    entry.url = href;
  }
  if (role === "heading" && Number.isInteger(node.level)) {
    parts.push("l" + node.level);
    entry.level = node.level;
  }
  // Editable AX values may include typed or autofilled credentials.
  if (!editable.has(role.toLowerCase()) && !node.password && typeof node.value === "number") {
    parts.push("value=" + node.value);
    entry.value = node.value;
  }
  return { ref: node.ref, text: "  ".repeat(entry.depth) + parts.join(" "), entry };
}

export function tree(value: unknown): Tree | undefined {
  if (value && typeof value === "object" && "nodes" in value && Array.isArray(value.nodes)) {
    return value as Tree;
  }
}

/// `text`: show every text line, or only those with these refs.
function pageLines({ nodes, url }: Tree, text: boolean | Set<string>, within?: string) {
  const byRef = new Map(nodes.map(node => [node.ref, node]));
  const children = new Set(nodes.flatMap(node => node.children ?? []));
  const visited = new Set<string>();
  const hidden = hiddenContent(nodes);
  function visit(ref: string, depth: number): PageLine[] {
    const node = byRef.get(ref);
    if (!node || visited.has(ref) || hidden.has(ref)) return [];
    visited.add(ref);
    const role = (node.role || "").toLowerCase();
    const explicit = ref === within || controls.has(role) || !role ||
      role === "iframe" || role === "iframepresentational" ||
      ((tableText.has(role) || textRoles.has(role) && (text === true || text && text.has(ref))) && !!node.name);
    const container = containers.has(role);
    const nested = editable.has(role) || node.password || role.startsWith("iframe") ? [] :
      (node.children ?? []).flatMap(child => visit(child, depth + Number(explicit || container)));
    return explicit || (container && nested.length) ? [line(node, depth, url), ...nested] : nested;
  }
  return within ? visit(within, 0) : nodes.filter(node => !children.has(node.ref)).flatMap(node => visit(node.ref, 0));
}

function bounded(...args: Parameters<typeof fitted>) {
  return fitted(...args).text;
}

/// The most lines that fit the budget, and their text.
function fitted(lines: string[], budget: number, prefix = "", suffix = "",
    maxBytes = Infinity, more = (count: number, _last: number) => `[… ${count} more lines]`) {
  const render = (size: number) => [
    prefix, ...lines.slice(0, size), size < lines.length ? more(lines.length - size, size - 1) : "", suffix,
  ].filter(Boolean).join("\n");
  const fits = (value: string) => Buffer.byteLength(value) <= maxBytes && tokens(value) <= budget;
  let low = 0;
  let high = Math.min(lines.length, 32);
  while (fits(render(high))) {
    if (high === lines.length) return { size: high, text: render(high) };
    low = high;
    high = Math.min(lines.length, high * 2);
  }
  while (low + 1 < high) {
    const mid = Math.floor((low + high) / 2);
    if (fits(render(mid))) low = mid;
    else high = mid;
  }
  const result = render(low);
  return fits(result) ? { size: low, text: result } : { size: 0, text: "[… truncated]" };
}

const nonce = () => randomBytes(4).toString("hex");
const root = (page: Tree) => page.nodes.find(node => node.role === "RootWebArea");

const stale = "Stale ref. Read a fresh snapshot.";

function fittedSnapshot(page: Tree, mode?: "full" | "interactive", within?: string, maxBytes?: number) {
  const id = nonce();
  const lines = pageLines(page, mode === "full", within);
  const title = clip(clean(root(page)?.name ?? ""), 80);
  const url = page.url ? clip(clean(page.url), 160) : undefined;
  const header = [page.tab && "tab " + page.tab, `<page ${id}>`,
    `page ${JSON.stringify(title)}${url ? " " + JSON.stringify(url) : ""}`].filter(Boolean).join("\n");
  const fit = fitted(lines.map(line => line.text), maxBytes && maxBytes > 6000 ? 4000 : 1500,
    header, `</page ${id}>`, maxBytes ?? 6000,
    (count, last) => `[… ${count} more nodes${last >= 0 ? " below " + lines[last].ref : ""}. Scope with within or scroll.]`);
  return { ...fit, lines, title, url };
}

export function snapshot(page: Tree, mode?: "full" | "interactive", within?: string, maxBytes?: number) {
  if (within && !page.nodes.some(node => node.ref === within)) return stale;
  return fittedSnapshot(page, mode, within, maxBytes).text;
}

/// The lines `snapshot` shows, as data, for clients that read JSON.
export function snapshotData(page: Tree, mode?: "full" | "interactive", within?: string, maxBytes?: number) {
  if (within && !page.nodes.some(node => node.ref === within)) throw new Error(stale);
  const { size, lines, title, url } = fittedSnapshot(page, mode, within, maxBytes);
  return {
    ...(page.tab && { tab: page.tab }), title, ...(url && { url }),
    nodes: lines.slice(0, size).map(line => line.entry),
    ...(size < lines.length && { more: lines.length - size }),
  };
}

function hiddenContent(nodes: Node[]) {
  const hidden = new Set<string>();
  const byRef = new Map(nodes.map(node => [node.ref, node]));
  const guarded = nodes.filter(node => editable.has((node.role || "").toLowerCase()) || node.password ||
    (node.role || "").toLowerCase().startsWith("iframe"));
  const queue = guarded.flatMap(node => (node.children ?? []).map(ref => byRef.get(ref)));
  for (const node of queue) {
    if (!node || hidden.has(node.ref)) continue;
    hidden.add(node.ref);
    for (const ref of node.children ?? []) queue.push(byRef.get(ref));
  }
  return hidden;
}

function prose(page: Tree) {
  const hidden = hiddenContent(page.nodes);
  return page.nodes.filter(node => !hidden.has(node.ref) && !!node.name);
}

export function read(page: Tree, from: number) {
  const id = nonce();
  const byRef = new Map(page.nodes.map(node => [node.ref, node]));
  const main = page.nodes.filter(node => node.role?.toLowerCase() === "main");
  const mainRefs = new Set<string>();
  for (const node of main) {
    if (mainRefs.has(node.ref)) continue;
    mainRefs.add(node.ref);
    for (const ref of node.children ?? []) {
      const child = byRef.get(ref);
      if (child) main.push(child);
    }
  }
  const paragraphs = prose(page).filter(node =>
    (!mainRefs.size || mainRefs.has(node.ref)) &&
    ["heading", "statictext"].includes((node.role || "").toLowerCase()));
  const lines = paragraphs.flatMap((node, index) => {
    const text = clean(node.name);
    if (!text || node.role.toLowerCase() === "statictext" && paragraphs[index - 1]?.role === "heading" &&
        clean(paragraphs[index - 1].name) === text) return [];
    const chars = Array.from(text);
    const chunks = [];
    for (let start = 0; start < chars.length; start += 160) chunks.push(chars.slice(start, start + 160).join(""));
    if (node.role === "heading") chunks[0] = "# " + chunks[0];
    return chunks;
  });
  return bounded(lines.slice(from), 2000, `<page ${id}>`, `</page ${id}>`, Infinity,
    (count, last) => `[… ${count} more lines. Read from=${from + last + 1}.]`);
}

export function find(page: Tree, text: string) {
  const id = nonce();
  const needle = clean(text).toLowerCase();
  const matches: string[] = [];
  let total = 0;
  for (const node of prose(page)) {
    const name = clean(node.name);
    const start = name.toLowerCase().indexOf(needle);
    if (start < 0) continue;
    total++;
    if (matches.length === 10) continue;
    const contextStart = Math.max(0, start - 24);
    const context = clip(name.slice(contextStart), Math.min(160, needle.length + 48));
    matches.push(`${node.ref} ${node.role || "text"} ${JSON.stringify((contextStart ? "…" : "") + context)}`);
  }
  const lines = total > 10 ? [...matches, `[… ${total - 10} more matches. Refine the search.]`] : matches;
  if (!lines.length) return "No matches.";
  return bounded(lines, 300, `<page ${id}>`, `</page ${id}>`, Infinity,
    (_count, last) => `[… ${total - last - 1} more matches. Refine the search.]`);
}

export function applyEngineDiffs(page: Tree, diffs: { removed?: string[]; upsert?: Node[] }[]) {
  const nodes = new Map(page.nodes.map(node => [node.ref, node]));
  for (const diff of diffs) {
    for (const ref of diff.removed ?? []) nodes.delete(ref);
    for (const node of diff.upsert ?? []) nodes.set(node.ref, node);
  }
  return { nodes: Array.from(nodes.values()) };
}

export function changes(before: Tree, after: Tree) {
  const a = new Map(before.nodes.map(node => [node.ref, JSON.stringify(node)]));
  let count = 0;
  for (const node of after.nodes) {
    if (a.get(node.ref) !== JSON.stringify(node)) count++;
    a.delete(node.ref);
  }
  return (count + a.size) / Math.max(1, before.nodes.length, after.nodes.length);
}

export type Dialog = { type: string; message: string; origin: string };

/// The JavaScript dialog a browser reply reports as open.
export function dialogOf(value: unknown): Dialog | undefined {
  const dialog = value && typeof value === "object" && "dialog" in value ? value.dialog : undefined;
  if (!dialog || typeof dialog !== "object") return undefined;
  const { type, message, origin } = dialog as Record<string, unknown>;
  return {
    type: typeof type === "string" && /^[a-z]{1,16}$/.test(type) ? type : "dialog",
    message: typeof message === "string" ? clip(clean(message), 200) : "",
    origin: typeof origin === "string" && URL.canParse(origin) ? new URL(origin).host : "",
  };
}

/// An open dialog blocks the page. Its message is page text, so it goes
/// inside the page markers like any other.
export function dialogResult(header: string, dialog: Dialog) {
  const id = nonce();
  return [header, `<page ${id}>`, `dialog ${dialog.type} ${JSON.stringify(dialog.message)}${dialog.origin ? ` (${dialog.origin})` : ""}`, `</page ${id}>`,
    "Answer it with act {type: \"dialog\", accept}."].filter(Boolean).join("\n");
}

export function actResult(before: Tree | undefined, after: Tree | undefined, outcomes: string[],
    elapsed: number, settled: boolean) {
  const header = [...outcomes, `settled: ${settled} · ${elapsed} ms`].join("\n");
  if (!after) return bounded([], 500, header);
  const id = nonce();
  // The diff includes text, so a status message an action shows ("Saved")
  // reaches the model. A whole-page reply keeps that text and is otherwise
  // interactive.
  const lines = pageLines(after, true);
  const prior = before && pageLines(before, true);
  const previous = new Map(prior?.map(line => [line.ref, line.text]));
  const currentRefs = new Set(lines.map(line => line.ref));
  const priorOrder = prior?.filter(line => currentRefs.has(line.ref)).map(line => line.ref);
  const currentOrder = lines.filter(line => previous.has(line.ref)).map(line => line.ref);
  const reordered = priorOrder?.some((ref, index) => ref !== currentOrder[index]);
  const diff: string[] = [];
  const changed = new Set<string>();
  for (const line of lines) {
    const old = previous.get(line.ref);
    if (old !== line.text) {
      diff.push(`${old === undefined ? "+" : "~"} ${line.text}`);
      changed.add(line.ref);
    }
    previous.delete(line.ref);
  }
  for (const ref of previous.keys()) diff.push("- " + ref);
  const title = JSON.stringify(clip(clean(root(after)?.name ?? ""), 80));
  const url = after.url ? " " + JSON.stringify(clip(clean(after.url), 160)) : "";
  const navigated = before && root(before)?.ref !== root(after)?.ref;
  const full = [`page ${title}${url}`,
    ...pageLines(after, !!before && !navigated && changed).map(line => line.text)];
  const replace = !before || navigated || reordered || tokens(diff.join("\n")) > tokens(full.join("\n"));
  const label = replace ? `\nsnapshot${navigated ? " · navigated" : ""}` : "";
  return bounded(replace ? full : diff, 500, header + label + `\n<page ${id}>`, `</page ${id}>`,
    navigated ? 4000 : Infinity, (count) => `[… ${count} more changes. Read a fresh snapshot.]`);
}

export function tabsResult(tabs: unknown[]) {
  const id = nonce();
  const lines = tabs.map(value => {
    const tab = value as { tab?: string; spaceTab: string; title: string; url: string };
    const meta = [clean(tab.spaceTab), tab.tab && "tab " + clean(tab.tab)].filter(Boolean).join(" ");
    const info = ` ${JSON.stringify(clean(tab.title))} ${JSON.stringify(clean(tab.url))}`;
    let size = Math.min(info.length, 160);
    while (size > 0 && tokens(meta + clip(info, size)) > 25) size--;
    return meta + (size ? clip(info, size) : "");
  });
  return bounded(lines, 1200, `<page ${id}>`, `</page ${id}>`);
}
