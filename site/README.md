# jaal's website

The landing page and its waitlist: Next.js 16, no CSS framework.

```sh
bun install
bun run dev      # http://localhost:4317
bun run test     # the waitlist store
bun run build && bun run start
```

- The sky at the top and bottom is a WebGL shader (`components/DitherSky.tsx`). Its colors live in `lib/sky.ts`. Without WebGL 2 it falls back to a plain CSS gradient.
- The window in the hero is drawn in HTML from `docs/design/lokha.html`, not a screenshot. Swap it for real captures once the Lokha look ships.
- Signups go to `data/waitlist.jsonl`, one JSON object a line (`email`, `joinedAt`, and `platform` once they answer). `WAITLIST_FILE` moves it. `data/` is gitignored: it holds real people's addresses. A host with a read-only disk, such as Vercel, needs a database behind the three functions in `lib/waitlist.ts`.
- The look is written down in `.critly/direction.md`.
