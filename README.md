# nameplate

**Every Eichfrist of your installed base, with its Herleitung.**

[![crates.io](https://img.shields.io/crates/v/nameplate.svg)](https://crates.io/crates/nameplate)
[![docs.rs](https://img.shields.io/docsrs/nameplate-core)](https://docs.rs/nameplate-core)
[![CI](https://github.com/hupe1980/nameplate/actions/workflows/ci.yml/badge.svg)](https://github.com/hupe1980/nameplate/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#licence)

A German metering operator may not use a meter past its Eichfrist, the legal verification
period (MessEG § 37). nameplate derives that date for every electricity, gas, water and heat
meter under MessEV § 34 and Anlage 7. Each date names the provision that produces it and quotes
it word for word, so anyone can check it.

<a href="https://hupe1980.github.io/nameplate/docs/desk/">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/horizon-dark.webp">
    <img alt="The desk: when the Eichfristen of 53,568 meters end, per Bauart and year" src="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/horizon-light.webp">
  </picture>
</a>

## Status

**Experimental, pre-1.0.** The contracts, the API and the schema may still change, without
migration; the CHANGELOG names every such change.

## What's in the box

| | |
|---|---|
| **The rule** | Eichfrist under MessEV § 34 and the 32 supply-meter rows of Anlage 7, including re-verification, disuse, early end (MessEG § 37 Abs. 2) and a timely application (§ 38). Sampling under GM-VA SPV. The independent [`metering`](https://crates.io/crates/metering) crate recomputes every date; if the two disagree, nameplate refuses. A weekly *Regelwächter* checks every quotation against the published law. |
| **The register** | `nameplated`: your installed base as append-only facts in PostgreSQL 18, on two time axes (*Stichtag*, *Kenntnisstand*). Corrections cite what they correct. Gateways, Steuerboxen and CLS modules live there too, without a Frist. |
| **The import** | ERP exports (nameplate's column list or SAP IS-U as it is) read through a profile, previewed, committed as one change set. The same file twice records nothing. |
| **The findings** | Fourteen checks over the register and the gateways' operation, gravest first, each quoting its rule and naming the first step. |
| **The plans** | What is due as visits per month under a capacity, one visit per building across media. Scenarios side by side, MsbG § 37 Abs. 2 for iMSys rollouts. |
| **The work requests** | A committed plan sends each visit to your field service as a `work-request@1` Request (shadow mode until you name a receiver). Signed outcomes come back as removal, receipt and installation, with the new meter's Frist; what does not fit goes to a person. |
| **The gateways** | The smart meter gateways' state as imsys reports it, signed: certificate end, last contact, the meters each one hears. An expired certificate, a silent gateway, an unknown one or a meter heard far from where the register installed it becomes a finding. |
| **The lots** | The lots a Stichprobe could save, each counting down to its latest safe test start, with a Losakte for the test body. |
| **The query** | One line for desk, API, CLI and MCP: `frist:2027 sparte:gas -hersteller:EMH`. What it cannot read, it refuses with the position. |
| **AI at the edges** | Optional. A model proposes, nameplate judges, a person commits: a question becomes a query, an unknown export gets a profile, a Bauart an Anlage 7 row, a plate photo is compared with the register. Marked under Art. 50 of the AI Act, scored on fixed eval sets with published results: neither qwen3:8b nor qwen3.6:35b-a3b on Ollama passes a gate yet ([results](https://hupe1980.github.io/nameplate/docs/ai/#measured)). Without a model nothing is missing but the proposals. |
| **The desk** | Keyboard-first web UI: horizon, findings, devices, plans, lots, import, time travel, ⌘K. WCAG 2.2 AA, light and dark. |
| **The interfaces** | REST (OpenAPI 3.1, RFC 9457), CloudEvents as a feed or signed Standard Webhooks, and a read-only MCP server. Sign-in with your identity provider's access tokens (RFC 9068); without it, loopback only. |

nameplate computes; **the Eichbehörde decides**. A step that rests on interpretation rather
than the wording alone is marked as such.

<table>
<tr>
<td width="50%"><a href="https://hupe1980.github.io/nameplate/docs/desk/#gerat"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/device-dark.webp"><img alt="A device: Eichfrist expired on 31.12.2025, its nameplate, place and derivation" src="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/device-light.webp"></picture></a></td>
<td width="50%"><a href="https://hupe1980.github.io/nameplate/docs/register/#korrekturen-statt-uberschreiben"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/device-life-dark.webp"><img alt="A device's life: marking M16 corrected to M17, the original struck through" src="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/device-life-light.webp"></picture></a></td>
</tr>
<tr>
<td><a href="https://hupe1980.github.io/nameplate/docs/findings/"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/findings-dark.webp"><img alt="The findings, gravest first: meters installed after their Eichfrist ran out" src="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/findings-light.webp"></picture></a></td>
<td><a href="https://hupe1980.github.io/nameplate/docs/plans/"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/plan-dark.webp"><img alt="A plan: 1,648 gas meters in 1,242 visits over five months, none late, with its scenarios" src="https://raw.githubusercontent.com/hupe1980/nameplate/main/site/static/screenshots/plan-light.webp"></picture></a></td>
</tr>
</table>

## Try it

**One date, no install:** [the calculator](https://hupe1980.github.io/nameplate/calculator/)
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

With [just](https://just.systems), `just dev` does all of that and adds the desk with hot reload.


**As a container,** for amd64 and arm64, signed with its SBOM and provenance:

```sh
docker pull ghcr.io/hupe1980/nameplate-nameplated:0.6.0
gh attestation verify oci://ghcr.io/hupe1980/nameplate-nameplated:0.6.0 --owner hupe1980
```

**Beside fieldlink** 0.6.0, the field service platform: `just demo` starts both with one identity
provider, `just rehearsal` plays a plan from the commit to the new meter in the register.

Then ask it from anywhere:

```sh
curl -s localhost:8080/api/v1/devices/E-0005308 | jq .frist.summary
claude mcp add --transport http nameplate http://127.0.0.1:8080/mcp
```

## Documentation

The [documentation](https://hupe1980.github.io/nameplate/docs/) is in English and
[German](https://hupe1980.github.io/nameplate/de/docs/). Start with
[Getting started](https://hupe1980.github.io/nameplate/docs/getting-started/); new to German
metering law, read the [glossary](https://hupe1980.github.io/nameplate/docs/glossary/). The
[register](https://hupe1980.github.io/nameplate/docs/register/),
[ERP import](https://hupe1980.github.io/nameplate/docs/erp-import/),
[plans](https://hupe1980.github.io/nameplate/docs/plans/),
[work requests](https://hupe1980.github.io/nameplate/docs/work-requests/),
[gateways](https://hupe1980.github.io/nameplate/docs/gateways/),
[lots](https://hupe1980.github.io/nameplate/docs/lots/),
[API](https://hupe1980.github.io/nameplate/docs/api/),
[events](https://hupe1980.github.io/nameplate/docs/events/),
[MCP](https://hupe1980.github.io/nameplate/docs/mcp/),
[AI proposals](https://hupe1980.github.io/nameplate/docs/ai/),
[sign-in](https://hupe1980.github.io/nameplate/docs/sign-in/),
[your own service](https://hupe1980.github.io/nameplate/docs/own-service/) and
[operations](https://hupe1980.github.io/nameplate/docs/operations/) pages cover the rest.
Code, identifiers and the wire format are English; the desk and the statutory terms stay
German (*Eichfrist*, *Stichtag*, *Bauart*), as the law is.

## Layout

| Path | What |
|---|---|
| `crates/nameplate-core` | The domain: Eichfrist, Stichprobe, Herleitung, the contracts `nameplate.rule/1` and `nameplate.fact/1`, the register's pure projection, the import's profiles and staging. No I/O, wasm-clean. |
| `crates/nameplate` | The `nameplate` command, a thin shell over the core. |
| `crates/nameplate-events` | The CloudEvents catalogue (`de.nameplate.*`) and its JSON Schemas. |
| `crates/nameplate-service` | The service shell: settings, probes, shutdown, telemetry, RFC 9457 problems, hardened headers, sign-in, Standard Webhooks, the SPA host. Domain-free; write a sibling daemon with it. |
| `services/nameplated` | The register daemon: PostgreSQL store, the import, REST API, MCP, event outbox and webhooks, work requests and their outcomes, AI proposals and evals, admin commands, the Musterstadt generator. |
| `evals/` | The eval sets for AI proposals, generated by `make.mjs`, and the published scores in `results/`. |
| `deploy/` | The database roles, and `demo/`: nameplate and fieldlink side by side in Compose. |
| `scripts/` | The rehearsal against the demo, the gateway example, the performance runs, the Regelwächter and the site check. |
| `desk/` | The desk: React 19, React Aria, TanStack Router and Query, a client generated from the OpenAPI document, Playwright and axe tests. |
| `tools/nameplate-wasm` | The calculator's WebAssembly module: imports nothing, exports three functions. |
| `site/` | The Zola site in English and German: landing page, calculator, documentation, glossary. |

## Develop

[`just`](https://just.systems) lists every recipe; `just doctor` names any missing tool and
`just ci` runs what CI runs. The database tests need `NAMEPLATE_TEST_DATABASE_URL` (the owner
URL above); without it they skip.

Security: see [SECURITY.md](SECURITY.md). Changes: [CHANGELOG.md](CHANGELOG.md).

## Part of the Open Utility Stack

nameplate is the platform for the installed base: devices, where they are installed, and
their Eichfrist in the [Open Utility
Stack](https://hupe1980.github.io/open-utility-stack/), open source for energy, e-mobility
and telco. Its services are a reference implementation: run them as they are, or build
your own on `nameplate-events`, `nameplate-service` and `nameplate-core`. It speaks the
stack's role contracts (`work-request@1`), so any system that speaks them can work beside
it or take its place. See the
[platforms](https://hupe1980.github.io/open-utility-stack/docs/platforms/) and the
[contracts](https://hupe1980.github.io/open-utility-stack/docs/contracts/).

## Licence

MIT or Apache-2.0, at your option.
