# AGENTS.md — desk/

The nameplate desk, the register's web UI: React 19, TypeScript (strict, with
`exactOptionalPropertyTypes`), Vite, React Aria Components, TanStack Router and Query,
openapi-fetch. `nameplated serve` hosts the built files from `desk/dist`.

## Run it

```bash
just db-up && just schema && just seed   # once: PostgreSQL 18 and Stadtwerke Musterstadt
just serve                               # build the desk, serve it and the API on :8080
just desk-dev                            # hot reload on :5173 against the running daemon
just desk-gen                            # regenerate src/api/schema.ts from services/nameplated/openapi.json
just desk-check                          # generated types current, tsc, biome, vitest, build: part of `just ci`
just desk-e2e                            # Playwright + axe against `just serve`
just screenshots                         # the README's and the site's pictures, as WebP
```

## Rules

- **The desk computes nothing that decides.** A Frist, a status, a due date, a count
  comes from the API; the desk renders it. Only `src/format/` turns a day, an instant or
  a number into text (`31.12.2026`, `53.464`).
- **Only the API.** Every read goes through `src/api/client.ts` with the types generated
  from the OpenAPI document. A new field starts in `services/nameplated/src/api.rs`, then
  `NAMEPLATE_BLESS=1 cargo test -p nameplated --test openapi`, then `just desk-gen`.
  Never edit `src/api/schema.ts`; `npm run gen -- --check` fails on a hand edit.
- **Dates stay strings.** Days are `YYYY-MM-DD`, instants RFC 3339; compare them as
  strings, never through `Date`. Today is the server's (`serverToday`), not the browser's.
- **The service pages, the desk does not.** Lists use the API's `cursor`/`next_cursor`;
  never sort, filter or count a page as if it were the whole list.
- **Both time axes live in the URL.** `on` and `known_at` are search params, so a link
  shows the recipient exactly what you saw.
- **Every word comes from `src/i18n/de.ts`.** German, „du", no English on screen. A
  sentence with a value is a function, so word order stays German. Statutory terms
  (Eichfrist, Stichtag, Kenntnisstand, Bauart) are never translated.
- **Text from facts is text.** Never `dangerouslySetInnerHTML`, never build markup from a
  fact; `e2e/hostile.spec.ts` records markup in a fact and proves it renders literally.
- **No inline script, styles only by class.** The server's CSP allows scripts from
  `'self'` and styles with the page's nonce; `e2e/desk.spec.ts` checks it.
- **Accessible by construction.** Use React Aria components for anything interactive;
  colour never carries meaning alone (a word and a sign go with it); every view passes
  axe at WCAG 2.2 AA in light and dark. Keyboard first: ⌘K, `/`, arrow keys.
- **Tokens, not values.** Colours, sizes and radii come from `src/design/tokens.css`,
  shared with the site.
