# nameplate

**Every Eichfrist of your installed base, with its Herleitung.**

A German metering operator may not use a meter past its Eichfrist, the legal verification
period (MessEG § 37). nameplate derives that date for every electricity, gas, water and heat
meter under MessEV § 34 and Anlage 7. Each date names the provision that produces it and quotes
it word for word, so anyone can check it.

> Pre-1.0: the contracts, the API and the schema may still change, without migration.

<a href="https://hupe1980.github.io/nameplate/docs/schreibtisch/">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/horizon-dark.webp">
    <img alt="The desk: when the Eichfristen of 53,568 meters end, per Bauart and year" src="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/horizon-light.webp">
  </picture>
</a>

## What's in the box

| | |
|---|---|
| **The rule** | Eichfrist under MessEV § 34 and the 32 supply-meter rows of Anlage 7, with re-verification, disuse, PTB type approvals, early end (MessEG § 37 Abs. 2) and a timely application (§ 38). Sampling under GM-VA SPV: is a lot savable, with which plan, and by when must testing start. The independent [`metering`](https://crates.io/crates/metering) crate recomputes every § 34 date; if the two disagree, nameplate refuses rather than pick one. |
| **The register** | `nameplated`: your installed base as append-only facts in PostgreSQL 18, on two time axes, the *Stichtag* (when it was true) and the *Kenntnisstand* (when the register learnt it). Corrections cite what they correct; identities are checked, never silently merged. Every device's Frist is re-derived on every fact and stored with the rule version that produced it. |
| **The desk** | A fast, keyboard-first web UI: the deadline horizon, the due list, a device with its derivation and its life, time travel, ⌘K search. WCAG 2.2 AA, light and dark. |
| **The interfaces** | REST API (OpenAPI 3.1, RFC 9457 problems, idempotent fact writes), events as CloudEvents via a pull feed or signed Standard Webhooks, and a read-only MCP server for AI assistants. |

nameplate computes; **the Eichbehörde decides**. A step that rests on interpretation rather
than the wording alone is marked as such.

<table>
<tr>
<td width="50%"><a href="https://hupe1980.github.io/nameplate/docs/schreibtisch/#gerat"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/device-dark.webp"><img alt="A device: Eichfrist expired on 31.12.2025, its nameplate, place and derivation" src="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/device-light.webp"></picture></a></td>
<td width="50%"><a href="https://hupe1980.github.io/nameplate/docs/register/#korrekturen-statt-uberschreiben"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/device-life-dark.webp"><img alt="A device's life: marking M16 corrected to M17, the original struck through" src="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/device-life-light.webp"></picture></a></td>
</tr>
<tr>
<td><a href="https://hupe1980.github.io/nameplate/docs/schreibtisch/#falligkeitsliste"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/due-dark.webp"><img alt="The due list, filtered to overdue meters" src="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/due-light.webp"></picture></a></td>
<td><a href="https://hupe1980.github.io/nameplate/docs/schreibtisch/#tastatur"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/palette-dark.webp"><img alt="⌘K search by any identity" src="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/palette-light.webp"></picture></a></td>
</tr>
</table>

## Try it

**One date, no install:** [the calculator](https://hupe1980.github.io/nameplate/rechner/)
runs as WebAssembly in your browser and sends nothing. Or on the command line:

```console
$ cargo install nameplate
$ nameplate eichfrist 6.3 M19
Die Eichfrist endet am 31.12.2027.

Warum?
  1. Elektronischer Elektrizitätszähler …: Anlage 7 Nr. 6.3 → 8 Jahre
  2. Kennzeichnung „M19": Metrologie-Kennzeichnung „M" mit den letzten zwei Ziffern des Jahres → 2019
  3. In Verkehr gebracht im Jahr 2019 vermutet → Fristbeginn 2019
  4. Rechnerisches Ende im Jahr 2027 …; die Eichfrist endet erst mit dem Ende dieses Jahres → 31.12.2027
```

**The whole register,** with Stadtwerke Musterstadt, a synthetic utility of 48,000 meters:

```sh
docker compose up -d                                   # PostgreSQL 18 on 127.0.0.1:55434
cargo build --release -p nameplated && (cd desk && npm ci && npm run build)
export NAMEPLATE_OWNER_URL=postgres://nameplate_owner:nameplate_owner@127.0.0.1:55434/nameplate
export NAMEPLATE_DATABASE_URL=postgres://nameplate_app:nameplate_app@127.0.0.1:55434/nameplate
./target/release/nameplated schema && ./target/release/nameplated seed
./target/release/nameplated serve                      # http://127.0.0.1:8080
```

Then ask it from anywhere:

```sh
curl -s localhost:8080/api/v1/devices/E-0005308 | jq .frist.summary
claude mcp add --transport http nameplate http://127.0.0.1:8080/mcp
```

## Documentation

The [documentation](https://hupe1980.github.io/nameplate/docs/) is in German, like the
desk and the law it implements. Start with [Einstieg](https://hupe1980.github.io/nameplate/docs/einstieg/);
the [register](https://hupe1980.github.io/nameplate/docs/register/),
[API](https://hupe1980.github.io/nameplate/docs/api/),
[events](https://hupe1980.github.io/nameplate/docs/ereignisse/),
[MCP](https://hupe1980.github.io/nameplate/docs/mcp/) and
[operations](https://hupe1980.github.io/nameplate/docs/betrieb/) pages cover the rest.
Code, identifiers and the wire format are English; statutory terms stay German
(*Eichfrist*, *Stichtag*, *Bauart*).

## Layout

| Path | What |
|---|---|
| `crates/nameplate-core` | The domain: Eichfrist, Stichprobe, Herleitung, the contracts `nameplate.rule/1` and `nameplate.fact/1`, the register's pure projection. No I/O, wasm-clean. |
| `crates/nameplate` | The `nameplate` command, a thin shell over the core. |
| `crates/nameplate-events` | The CloudEvents catalogue (`de.nameplate.*`) and its JSON Schemas. |
| `crates/nameplate-service` | The service shell: settings, probes, shutdown, telemetry, RFC 9457 problems, hardened headers, the SPA host. Domain-free; write a sibling daemon with it. |
| `services/nameplated` | The register daemon: PostgreSQL store, REST API, MCP, event outbox and webhooks, admin commands, the Musterstadt generator. |
| `desk/` | The desk: React 19, React Aria, TanStack Router and Query, a client generated from the OpenAPI document, Playwright and axe tests. |
| `tools/nameplate-wasm` | The calculator's WebAssembly module: imports nothing, exports three functions. |
| `site/` | The Zola site: landing page, calculator, documentation. |

## Develop

[`just`](https://just.systems) lists every recipe; `just doctor` names any missing tool and
`just ci` runs what CI runs. The database tests need `NAMEPLATE_TEST_DATABASE_URL` (the owner
URL above); without it they skip.

Security: see [SECURITY.md](SECURITY.md). Changes: [CHANGELOG.md](CHANGELOG.md).

## Licence

MIT or Apache-2.0, at your option.
