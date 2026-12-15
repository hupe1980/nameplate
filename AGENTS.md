# AGENTS.md

For every coding agent (and person) working here. [README.md](README.md) says what nameplate
is; the desk's own rules are in [desk/AGENTS.md](desk/AGENTS.md).

## Layout

| Path | What |
|---|---|
| `crates/nameplate-core` | The rule: Eichfrist, lots, plans, queries, Befunde. Pure, no I/O, also WebAssembly |
| `crates/nameplate` | The command line: an Eichfrist and a lot's sample without a register |
| `crates/nameplate-events` | The CloudEvents catalogue |
| `crates/nameplate-service` | The HTTP shell anyone can build a daemon on: sign-in, problems, health |
| `services/nameplated` | The daemon: register (PostgreSQL 18), API, hooks, sender, MCP, evals |
| `desk/` | The web desk (React) |
| `site/` | The Zola site, English at `/`, German at `/de/` |
| `evals/` | Generated eval sets and committed model reports |
| `deploy/` | Postgres init, the Compose demo beside fieldlink |

## Commands

`just` lists them. The ones you need: `just dev` (database, Musterstadt, daemon and desk with
hot reload), `just test`, `just lint`, `just fmt`, `just ci` (everything CI runs; start the
database first with `just db-up`), `just site-check`. Port 55434 taken? Set
`NAMEPLATE_POSTGRES_PORT`.

## Rules

- **Language.** Code, wire format, comments and docs in English. What a user reads on the desk
  is German („du"). Statutory terms stay German everywhere (Eichfrist, Stichtag, Bauart, Los,
  Befund); the glossary explains them.
- **The rule is cited.** A due date comes from a rule that quotes its paragraph verbatim.
  No quote, no rule. A model never decides a Frist.
- **Refuse with a reason.** Input from other systems is refused with a named reason, never
  repaired. No panic, no unbounded allocation on any input.
- **Hard cuts.** Before 1.0 a breaking change needs no migration: change the schema in
  `services/nameplated/schema.sql`, note it in `CHANGELOG.md`.
- **API first.** A new field starts in `services/nameplated/src/api.rs` (or `api/`), then
  `NAMEPLATE_BLESS=1 cargo test -p nameplated --test openapi`, then `just desk-gen`.
- **Comments and docs are short.** Say why, not what. Docs explain how it works today; the
  CHANGELOG says what changed.
- **Research stays local.** `concepts/`, `specs/` and `FEEDBACK_*.md` are gitignored; nothing
  committed may read them.

## Before you hand back

`just ci` green, and the site and READMEs say what the change did.
