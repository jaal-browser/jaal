import { describe, expect, test } from "bun:test";
import { parseBrowserTool } from "./browser-tools";
import { OutsideSteps } from "./outside-steps";

const call = (name: string, args: object = {}) =>
  parseBrowserTool(name, { title: "Open an HTTP(S) page and return its snap", ...args });

const form = {
  tab: "t1",
  url: "http://127.0.0.1:54804/",
  nodes: [
    { ref: "e1", role: "RootWebArea", name: "A5 form", children: ["e2", "e3"] },
    { ref: "e2", role: "textbox", name: "Email" },
    { ref: "e3", role: "button", name: "Submit​ fixture" },
  ],
};

describe("outside step labels", () => {
  test("name steps from the tool and the page, never the agent's title", () => {
    const steps = new OutsideSteps();
    const open = call("open", { url: "http://127.0.0.1:54804/" });
    expect(steps.title(open)).toBe("Opened 127.0.0.1");
    steps.learn(open, form);
    expect(steps.title(call("snapshot", { tab: "t1" }))).toBe("Read 127.0.0.1");
    expect(steps.title(call("act", { tab: "t1", actions: [{ type: "click", ref: "e3" }] })))
      .toBe("Clicked Submit fixture");
    expect(steps.title(call("act", {
      tab: "t1",
      actions: [{ type: "fill", ref: "e2", text: "a@b.c" }, { type: "click", ref: "e3" }],
    }))).toBe("Typed in Email and 1 more");
    expect(steps.title(call("tabs"))).toBe("Listed tabs");
  });

  test("an open teaches its tab's host even when the page carries no URL", () => {
    const steps = new OutsideSteps();
    const open = call("open", { url: "http://127.0.0.1:54804/" });
    steps.learn(open, { tab: "t3", nodes: form.nodes });
    expect(steps.title(call("snapshot", { tab: "t3" }))).toBe("Read 127.0.0.1");
  });

  test("pages the agent never read still get a plain label", () => {
    const steps = new OutsideSteps();
    expect(steps.title(call("act", { tab: "t9", actions: [{ type: "click", ref: "e7" }] })))
      .toBe("Clicked a control");
    expect(steps.title(call("screenshot", { tab: "t9" }))).toBe("Looked at the page");
  });

  test("tab lists and act changes teach hosts and names", () => {
    const steps = new OutsideSteps();
    steps.learn(call("tabs"), [{ tab: "t2", spaceTab: "s1", title: "Docs", url: "https://docs.example.com/a" }]);
    expect(steps.title(call("read", { tab: "t2" }))).toBe("Read docs.example.com");
    const act = call("act", { tab: "t2", actions: [{ type: "click", ref: "e1" }] });
    steps.learn(act, { diffs: [{ upsert: [{ ref: "e5", role: "link", name: "Pricing" }] }] });
    expect(steps.title(call("act", { tab: "t2", actions: [{ type: "click", ref: "e5" }] })))
      .toBe("Clicked Pricing");
  });

  test("labels stay within the 40 characters the step line has", () => {
    const steps = new OutsideSteps();
    const long = { ...form, nodes: [{ ref: "e3", role: "button", name: "Accept every optional cookie and continue to the site" }] };
    steps.learn(call("open", { url: "http://127.0.0.1:54804/" }), long);
    const title = steps.title(call("act", {
      tab: "t1",
      actions: [{ type: "click", ref: "e3" }, { type: "press", ref: "e3", key: "Enter" }],
    }));
    expect(Array.from(title).length).toBeLessThanOrEqual(40);
    expect(title).toEndWith("… and 1 more");
  });
});
