---
name: jaal-browser
description: Work in jaal from a local coding agent using the jaal CLI.
---

# Use jaal

Run `jaal guide` first. It covers every command and what exit codes mean.
Then run
`jaal status`. If jaal asks you to pair, wait for the user to approve in the
browser.

Run `jaal tabs` and `jaal snapshot TAB` to get element refs. Pass them to
`jaal act TAB ACTIONS_JSON` in an array of actions, such as
`[{"type":"click","ref":"e5"}]`. Get a fresh snapshot if a ref expires.

When jaal asks for approval or takeover, wait for the user. Use
`jaal session list` to find the thread and `jaal session stop ID` to stop it.
Use `jaal exec "TASK"` to hand the task to jaal's own agent. If it exits 2,
the task may still be running: inspect its session before you send it again.

Use `jaal repl 'CODE'` to do several steps in one call. Its bindings stay for
your next call.

For a CLI action you may need to retry, set `JAAL_REQUEST_ID` to a unique ID
before the first call. Keep the same ID on retry so jaal can reject a duplicate.
