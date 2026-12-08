import type { Node } from "./browser-format";

type Control = { role: string; name: string; next?: string };
type Step = {
  method: "act" | "read" | "find" | "sign_in";
  fill?: Record<string, string>;
  click?: string;
  text?: string;
  next?: string;
  shows: string;
};

const form = ["First name", "Last name", "Email", "Street", "City", "State", "Postcode", "Country"];
const boxes = (names: string[]) => names.map(name => ({ role: "textbox", name }));
const button = (name: string, next?: string) => ({ role: "button", name, next });
const link = (name: string, next: string) => ({ role: "link", name, next });

export const fixtures: { id: string; start: string; steps: Step[]; limit: number }[] = [
  { id: "F1", start: "form", limit: 3, steps: [
    { method: "act", fill: Object.fromEntries(form.map((name, index) => [name, "Answer " + (index + 1)])),
      click: "Submit", next: "submitted", shows: "Form submitted" },
  ] },
  { id: "F2", start: "shop", limit: 5, steps: [
    { method: "act", fill: { Search: "mugs" }, click: "Search shop", next: "results", shows: "Stone mug" },
    { method: "act", click: "Stone mug", next: "product", shows: "Stone mug" },
    { method: "find", text: "Price", shows: "$18.00" },
  ] },
  { id: "F3", start: "table1", limit: 7, steps: [
    ...[2, 3, 4, 5].map(i => ({
      method: "act" as const, click: "Next page", next: "table" + i, shows: "Member " + i + "-1",
    })),
  ] },
  { id: "F4", start: "login", limit: 6, steps: [
    { method: "sign_in", next: "settings", shows: "Signed in" },
    { method: "act", click: "Enable weekly summary", shows: "checked" },
    { method: "act", click: "Save settings", next: "saved", shows: "Settings saved" },
  ] },
];

type Page = { heading: string; controls?: Control[]; text?: string };
export function fixturePage(path: string): Page {
  switch (path) {
    case "form": return { heading: "Shipping form", controls: [...boxes(form), button("Submit", "submitted")] };
    case "submitted": return { heading: "Form submitted" };
    case "shop": return { heading: "Shop", controls: [...boxes(["Search"]), button("Search shop", "results")] };
    case "results": return { heading: "Search results", controls: [
      link("Glass mug", "glass"), link("Travel mug", "travel"), link("Stone mug", "product"),
    ] };
    case "glass": return { heading: "Glass mug", text: "Price $14.00" };
    case "travel": return { heading: "Travel mug", text: "Price $24.00" };
    case "product": return { heading: "Stone mug", text: "Price $18.00" };
    case "login": return { heading: "Sign in", controls: [
      ...boxes(["Username", "Password"]), button("Sign in", "settings"),
    ] };
    case "settings": return { heading: "Settings", controls: [
      { role: "checkbox", name: "Enable weekly summary" }, button("Save settings", "saved"),
    ] };
    case "saved": return { heading: "Settings saved" };
  }
  const page = Number(path.slice(-1));
  if (/^table[1-5]$/.test(path)) return {
    heading: "Members · Page " + page,
    text: names(page).join("\n"),
    controls: page < 5 ? [link("Next page", "table" + (page + 1))] : [],
  };
  throw new Error("Unknown fixture " + path);
}

function names(page: number) {
  return Array.from({ length: 5 }, (_, index) => `Member ${page}-${index + 1}`);
}

export function fixtureTree(path: string, document: number, checked = false) {
  const page = fixturePage(path);
  const nodes: Node[] = [];
  const add = (role: string, name: string, extra: Partial<Node> = {}) => {
    const node: Node = { ref: "e" + (document * 100 + nodes.length + 1), role, name, children: [], ...extra };
    nodes.push(node);
    return node;
  };
  const root = add("RootWebArea", page.heading);
  const heading = add("heading", page.heading);
  const content = page.text?.split("\n").map(name => path.startsWith("table") ? add("cell", name) : add("StaticText", name)) ?? [];
  const controls = (page.controls ?? []).map(control => add(control.role, control.name, {
    ...(control.name === "Password" && { password: true }),
    ...(control.role === "checkbox" && { checked }),
  }));
  const parent = path.startsWith("table") ?
    add("table", "Members", { children: content.map(node => node.ref) }) : undefined;
  root.children = [heading, ...(parent ? [parent] : content), ...controls].map(node => node.ref);
  return { nodes, url: "http://127.0.0.1:38419/" + path };
}

export function fixtureHtml(path: string) {
  const page = fixturePage(path);
  const body = path.startsWith("table") ? `<table aria-label="Members"><tbody>${
    page.text!.split("\n").map(name => `<tr><td>${name}</td></tr>`).join("")
  }</tbody></table>` : page.text ? `<p>${page.text}</p>` : "";
  const controls = (page.controls ?? []).map(control => {
    switch (control.role) {
      case "textbox":
      case "checkbox": {
        const type = control.name === "Password" ? "password" : control.role === "textbox" ? "text" : "checkbox";
        return `<label>${control.name}<input type="${type}" required></label>`;
      }
      case "link": return `<a href="/${control.next}">${control.name}</a>`;
      default: return `<button type="submit" formaction="/${control.next}">${control.name}</button>`;
    }
  }).join("\n");
  return `<!doctype html><meta charset="utf-8"><title>${page.heading}</title>
    <h1>${page.heading}</h1>${body}<form>${controls}</form>`;
}
