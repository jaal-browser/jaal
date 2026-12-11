import type { BrowserRequest } from "./browser-tools";
import { tree } from "./browser-format";

type Page = { host: string; names: Map<string, string> };
type Action = Extract<BrowserRequest, { method: "act" }>["actions"][number];

const limit = 40;

function plain(text: string) {
  return text.replace(/[\p{Cc}\p{Cf}]/gu, " ").replace(/\s+/g, " ").trim();
}

function clip(text: string, room = limit) {
  const chars = Array.from(text);
  return chars.length <= room ? text : chars.slice(0, room - 1).join("").trimEnd() + "…";
}

function host(url: unknown) {
  try {
    return typeof url === "string" ? new URL(url).hostname : "";
  } catch {
    return "";
  }
}

/// Step labels for outside agents. Their own titles are free text the user
/// never wrote, so the thread names each step from the tool and its arguments,
/// the way built-in threads read ("Read 127.0.0.1", "Clicked Submit").
export class OutsideSteps {
  private pages = new Map<string, Page>();

  learn(call: BrowserRequest, result: unknown) {
    if (call.method === "tabs" && Array.isArray(result)) {
      for (const value of result) {
        const tab = value as { tab?: unknown; url?: unknown };
        if (typeof tab.tab === "string") this.page(tab.tab).host = host(tab.url) || this.page(tab.tab).host;
      }
      return;
    }
    const page = tree(result);
    const id = page?.tab ?? ("tab" in call ? call.tab : undefined);
    if (!id) return;
    const known = this.page(id);
    if (page) {
      // The engine's tree often has no URL; an open knows the one it asked for.
      known.host = host(page.url) || (call.method === "open" ? host(call.url) : "") || known.host;
      if (call.method === "open" || call.method === "snapshot" && !call.within) known.names.clear();
      this.name(known, page.nodes);
    }
    const diffs = call.method === "act" && result && typeof result === "object" && "diffs" in result ?
      result.diffs : undefined;
    if (Array.isArray(diffs)) {
      for (const diff of diffs) this.name(known, (diff as { upsert?: unknown }).upsert);
    }
  }

  private name(page: Page, nodes: unknown) {
    if (!Array.isArray(nodes)) return;
    for (const node of nodes as { ref?: unknown; name?: unknown }[]) {
      const name = typeof node.name === "string" ? plain(node.name) : "";
      if (typeof node.ref === "string" && name) page.names.set(node.ref, name);
    }
  }

  title(call: BrowserRequest): string {
    const on = "tab" in call ? this.pages.get(call.tab)?.host || "the page" : "";
    switch (call.method) {
      case "tabs": return "Listed tabs";
      case "open": return clip(`Opened ${host(call.url) || "a page"}`);
      case "snapshot":
      case "read": return clip(`Read ${on}`);
      case "screenshot": return clip(`Looked at ${on}`);
      case "find": return clip(`Looked for “${plain(call.text)}”`);
      case "list_accounts": return "Checked saved logins";
      case "sign_in": return clip(`Asked to sign in on ${on}`);
      case "request_takeover": return clip(`Handed ${on} to you`);
      case "navigate": return clip(`Went ${call.direction} on ${on}`);
      case "act": {
        const [first, ...rest] = call.actions;
        const more = rest.length ? ` and ${rest.length} more` : "";
        return clip(this.action(call.tab, first, on), limit - more.length) + more;
      }
    }
  }

  private action(tab: string, action: Action, on: string) {
    const name = this.pages.get(tab)?.names.get(action.ref) ?? "a control";
    const text = (key: string) => typeof action[key] === "string" ? plain(action[key]) : "";
    switch (action.type) {
      case "click": return `Clicked ${name}`;
      case "hover": return `Pointed at ${name}`;
      case "fill": return `Typed in ${name}`;
      case "press": return `Pressed ${text("key") || "a key"}`;
      case "select": return `Picked ${text("label") || "an option"}`;
      default: return `Scrolled ${on}`;
    }
  }

  private page(tab: string) {
    let page = this.pages.get(tab);
    if (!page) this.pages.set(tab, page = { host: "", names: new Map() });
    return page;
  }
}
