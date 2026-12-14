// Runs once in a fresh context. `repl` adds the calls and the printing an
// outside agent's `jaal repl` has; its context outlives one call.
(repl) => {
  const host = globalThis.__host;
  delete globalThis.__host;
  delete globalThis.Date;
  const stringify = JSON.stringify;
  const parse = JSON.parse;
  const call = (name, args) => {
    const reply = parse(host(name, stringify(args)));
    if (reply.error) throw new Error(reply.error);
    return reply.text;
  };

  // A handle holds its name here only. Turning one into text, JSON or a
  // number throws, so code can't take it for the value.
  const handles = new WeakMap();
  const refuse = () => {
    throw new TypeError("A secret works only as the text of a fill or in a fetch header. Nothing else can read it");
  };
  const secret = name => {
    if (typeof name !== "string" || !/^[A-Za-z_][A-Za-z0-9_]{0,63}$/.test(name)) {
      throw new TypeError("Give secret() the name from jaal secret set");
    }
    const handle = Object.freeze(Object.create(null, {
      toJSON: { value: refuse }, toString: { value: refuse }, valueOf: { value: refuse },
      [Symbol.toPrimitive]: { value: refuse },
    }));
    handles.set(handle, name);
    return handle;
  };
  const isHandle = value => typeof value === "object" && value !== null && handles.has(value);
  const filled = action => action && action.type === "fill" && isHandle(action.text)
    ? { ...action, text: { secret: handles.get(action.text) } } : action;

  const tab = (id, page) => {
    id = String(id);
    const act = actions => call("act", { tab: id, actions: Array.isArray(actions) ? actions.map(filled) : actions });
    const find = text => call("find", { tab: id, text });
    return {
      id, page,
      ...(!repl && { close: () => call("tabs", { close: id }) }),
      snapshot: (options = {}) => call("snapshot", { ...options, tab: id }),
      act,
      click: ref => act([{ type: "click", ref }]),
      fill: fields => act(Object.entries(fields).map(([ref, text]) => ({ type: "fill", ref, text }))),
      read: from => call("read", { tab: id, from }),
      find,
      refs: (text, role) => find(text).split("\n").flatMap(line => {
        const match = /^\s*(e\d+) (\S+) /.exec(line);
        return match && (!role || match[2] === role) ? [match[1]] : [];
      }),
      wait: milliseconds => call("wait", { milliseconds }),
    };
  };
  const open = url => {
    const page = call("open", { url });
    const id = /^tab (\S+)/.exec(page)?.[1];
    if (!id) throw new Error("Open did not return a browser tab");
    return tab(id, page);
  };
  const takeover = (active, reason) => call("request_takeover", { tab: active.id, reason });

  Object.assign(globalThis, {
    tabs: () => call("tabs", {}),
    tab,
    open,
    signIn: active => call("sign_in", { tab: active.id }),
    takeover,
  });
  if (!repl) return;

  const typing = (id, page) => {
    const active = tab(id, page);
    return Object.assign(active, { type: (ref, text) => active.fill({ [ref]: text }) });
  };
  const listBrowserTabs = () => parse(call("list_tabs", {}))
    .map(({ tab, title, url }) => Object.assign(typing(tab), { title, url }));
  const id = value => String(typeof value === "object" && value ? value.id : value);
  const openTab = url => {
    const { id, page } = open(url);
    return typing(id, page);
  };
  Object.assign(globalThis, {
    tab: typing,
    open: openTab,
    openTab,
    tabs: listBrowserTabs,
    listBrowserTabs,
    attachBrowserTab: wanted => {
      const found = listBrowserTabs().find(open => open.id === id(wanted));
      if (!found) throw new Error("Only tabs this session opened can be attached. See listBrowserTabs()");
      return found;
    },
    snapshot: (active, options) => tab(id(active)).snapshot(options),
    handOff: (active, { reason } = {}) => takeover({ id: id(active) }, reason),
    secret,
  });

  // A header's value may join text and handles: ["Bearer ", secret("KEY")].
  const header = ([name, value]) => [String(name), (Array.isArray(value) ? value : [value])
    .map(part => isHandle(part) ? { secret: handles.get(part) } : String(part))];
  globalThis.fetch = (url, { method = "GET", headers = {}, body, ...rest } = {}) => {
    const unknown = Object.keys(rest)[0];
    if (unknown) throw new TypeError(`fetch has no ${unknown} option`);
    const answer = parse(call("fetch", {
      url: String(url), verb: String(method).toUpperCase(),
      headers: Object.entries(headers).map(header),
      ...(body === undefined || body === null ? {} : { body: String(body) }),
    }));
    const { status } = answer;
    return {
      status, ok: status >= 200 && status < 300, headers: answer.headers,
      text: () => answer.body, json: () => parse(answer.body),
    };
  };

  const show = value => typeof value === "string" ? value : stringify(value) ?? String(value);
  let lines = [];
  const log = (...values) => {
    if (lines.length < 1000) lines.push(values.map(show).join(" "));
  };
  globalThis.console = Object.freeze({ log, info: log, warn: log, error: log });
  // What a call prints: its console lines, then the value it ended on.
  return value => {
    const printed = lines;
    lines = [];
    return (value === undefined ? printed : [...printed, show(value)]).join("\n");
  };
}
