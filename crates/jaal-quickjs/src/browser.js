(() => {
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

  const tab = (id, page) => {
    id = String(id);
    const act = actions => call("act", { tab: id, actions });
    const find = text => call("find", { tab: id, text });
    return {
      id, page,
      close: () => call("tabs", { close: id }),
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

  Object.assign(globalThis, {
    tabs: () => call("tabs", {}),
    tab,
    open: url => {
      const page = call("open", { url });
      const id = /^tab (\S+)/.exec(page)?.[1];
      if (!id) throw new Error("Open did not return a browser tab");
      return tab(id, page);
    },
    signIn: active => call("sign_in", { tab: active.id }),
    takeover: (active, reason) => call("request_takeover", { tab: active.id, reason }),
  });
})();
