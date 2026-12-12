+++
title = "Command line"
description = "Two programs: nameplate computes an Eichfrist or a sampling lot without a database, nameplated runs the register. Every command and option."
weight = 30

[extra]
group = "Get started"
+++

nameplate ships two command-line programs. `nameplate` applies the rule and needs nothing
else; `nameplated` runs the register on PostgreSQL. The program output is German, as the
product emits it.

## nameplate: the rule
`nameplate` needs no database. It answers the same questions as the
[calculator](@/calculator.md), with the same bytes.

```sh
cargo install nameplate
```

```console
$ nameplate eichfrist 6.3 M19
Die Eichfrist endet am 31.12.2027.

Warum?
  1. Elektronischer Elektrizitätszähler …: Anlage 7 Nr. 6.3 → 8 Jahre
  2. Kennzeichnung „M19": Metrologie-Kennzeichnung „M" mit den letzten zwei Ziffern des Jahres → 2019
  3. In Verkehr gebracht im Jahr 2019 vermutet → Fristbeginn 2019
  4. Rechnerisches Ende im Jahr 2027 …; die Eichfrist endet erst mit dem Ende dieses Jahres → 31.12.2027
```

The first argument is a row of MessEV Anlage 7 (here 6.3, electronic electricity meters,
eight years), the second the *Kennzeichnung* ([marking](@/docs/glossary.md#kennzeichnung))
on the meter. The answer is the last day of the *Eichfrist*
([verification period](@/docs/glossary.md#eichfrist)). In the terminal, each step is
followed by the verbatim text of the provision it applies.

| Command | What |
|---|---|
| `nameplate eichfrist <row> [<marking>]` | the Eichfrist of one device |
| `nameplate stichprobe …` | the sampling plan of a lot; see [Sampling](@/docs/sampling.md) |
| `nameplate losnummer <number>` | a *Losnummer* (lot number) under GM-VA SPV Anhang 7, position by position |
| `nameplate anlage7` | the 32 rows of Anlage 7 with their periods |
| `nameplate rule` | a [`nameplate.rule/1`](@/docs/contract.md) request from stdin |
| `nameplate quellen` | every cited provision with its source and number of citations; the [Regelwächter](@/docs/ai.md#the-regelwachter) reads `--json` |

Starts of the period other than the marking:

```sh
nameplate eichfrist 5.5.1 --verified 2020-03-15                  # verified on
nameplate eichfrist 6.3 --placed-on-market 2019-05-02            # proven placed on the market
nameplate eichfrist 6.3 --reverified 2024-05-10 --previous-last-day 2023-12-31
nameplate eichfrist 6.3 M19 --application 2027-09-01             # MessEG § 38
nameplate eichfrist 6.1 M11 --tests-began 2027 --extended 5      # lot passed
nameplate eichfrist 6.3 M19 --early-end 2025-03-03 --ground 4    # MessEG § 37 Abs. 2
```

`--json` prints every answer as JSON. Exit codes: `0` answered, `1` refused (the refusal
names code, field and reason), `2` wrong invocation.

`nameplate` checks an ERP export without a register, and proposes a profile for a new
export (see [ERP import](@/docs/erp-import.md)):

```sh
nameplate import zaehlerliste.csv                        # profile standard
nameplate import bestand.csv --profile sap-isu --json
nameplate profile zaehlerliste.csv > stadtwerke.toml     # proposal on stdout, notes on stderr
nameplate import zaehlerliste.csv --profile stadtwerke.toml
```

`nameplate import` exits with `0` when every row is readable, `1` when rows are rejected, and
`2` when the file or the profile cannot be read.

## nameplated: the register
`nameplated` needs PostgreSQL 18; the connection comes from the environment, see
[Operations](@/docs/operations.md#settings). Every command accepts `--json`.

| Command | What |
|---|---|
| `nameplated schema` | creates the schema in an empty database (needs `NAMEPLATE_OWNER_URL`); an existing schema is left as it is |
| `nameplated seed [--scale N] [--seed S] [--on DAY]` | generates Stadtwerke Musterstadt, a fictional utility, in an empty register; ×1 is 48,000 devices. `--once` leaves a filled register alone, `--sites FILE` also writes invented addresses for fieldlink |
| `nameplated seed --export FILE` | writes Musterstadt as a [column list](@/docs/erp-import.md#the-column-list), without a database |
| `nameplated import FILE [--profile P]` | the [preview](@/docs/erp-import.md#the-preview) of an ERP export against the register; writes nothing |
| `nameplated import FILE --commit --by HANDLE` | preview and commit in one step, as one change set |
| `nameplated record` | records facts from stdin: one, or a list of at most 10,000, in one transaction |
| `nameplated device <id>` | one device, by any of its identities |
| `nameplated place <place>` | what is installed at a place |
| `nameplated find '<query>'` | the devices matching a [query](@/docs/queries.md), by due date |
| `nameplated findings` | the [Befunde](@/docs/findings.md), most urgent first |
| `nameplated horizon` | Fristen per *Bauart* (meter type) and year |
| `nameplated plan new --title T --scope '<query>' --start YYYY-MM --capacity N` | the preview of a [plan](@/docs/plans.md); with `--compare N`, `--separate`, `--target DAY`, `--reason imsys --notice DAY`; with `--save` stored as a draft |
| `nameplated plans` | all plans |
| `nameplated lots --land NW --capacity 60` | the [Lose](@/docs/lots.md) (lots), the ones still savable first |
| `nameplated lot <id> --land NW --capacity 60` | one lot as a countdown; with `--losakte FILE` the *Losakte* (lot file), with `--category 4.3` in another category |
| `nameplated plan show <plan>` | one plan, by id or number (`P-3`), with waves and progress |
| `nameplated plan commit <id> --by HANDLE` | commit a draft |
| `nameplated plan withdraw <plan> --by HANDLE --why REASON` | withdraw a committed plan |
| `nameplated work show <plan>\|<request> [--state S,…]` | the [work requests](@/docs/work-requests.md) of a plan, or one with its lines and notes |
| `nameplated work export <plan>` | the work requests of a plan as JSON Lines |
| `nameplated work receive` | take an outcome from stdin, as if it had been delivered |
| `nameplated rederive [--apply]` | derive every Frist again; without `--apply` only report |
| `nameplated serve [--bind ADDR] [--desk DIR] [--today DAY]` | serve the desk, API, MCP, events and work requests |
| `nameplated propose query '<question>'` | a question as a [query](@/docs/queries.md), proposed by the model and checked by the parser; needs `NAMEPLATE_MODEL` |
| `nameplated propose profile FILE [--profile P]` | a profile for an export that `P` reads badly, judged over the whole file; exit 1 if it reads worse |
| `nameplated eval <set>[,<set>…] [--dir evals] [--perturbed] [--report FILE]` | score a model on [eval sets](@/docs/ai.md#measure-before-you-trust): `questions`, `bauarten`, `dialects`, `nameplates` or `all`; exit 1 below the threshold. `--report` writes model, machine and result as JSON |
| `nameplated healthcheck` | exit 0 when the probe of a running `serve` reports ready; for containers without a shell |

Every reading command takes `--on` for the *Stichtag*
([as-of date](@/docs/glossary.md#stichtag)); `device` and `place` also take `--known-at`
for the *Kenntnisstand* ([as-known date](@/docs/glossary.md#kenntnisstand)). `find` pages
with `--cursor` (the `next_cursor` of the previous page) and `--limit`; `horizon` reaches up
to a year with `--to`. When nameplate refuses a query, a `^` points at the spot and the
command exits with code 2.

```console
$ nameplated find 'befund:vorzeitig sparte:strom' --limit 2
53 Geräte · Befund Eingebaut, Eichfrist vorzeitig beendet · Sparte Strom · Stichtag 02.11.2026
04.01.2025  E-0009017    XMB Beispielzähler eHZ-B vorzeitig beendet DE9999901234500000000000000007729  [vorzeitig]
15.01.2025  E-0045371    XMA Musterzähler E3      vorzeitig beendet DE9999901234500000000000000039008  [vorzeitig]
… weiter mit --cursor 2025-01-15_015678de-8c10-7b26-a20c-e509714002f1.7e1b5fc0
```

With a model configured (see [AI proposals](@/docs/ai.md)), `propose` proposes and writes
nothing; `eval` measures whether you can trust the model. Without `NAMEPLATE_MODEL`, `eval`
scores the sets' own reference answers.

```console
$ nameplated propose query 'Gaszähler, deren Frist 2027 endet'
sparte:gas frist:2027
KI-generiert: Vorschlag eines Sprachmodells (Art. 50 KI-Verordnung). Prüfe ihn, bevor du ihn übernimmst. (anthropic:claude-sonnet-5-5)
$ nameplated propose profile stadtwerk.csv > stadtwerk.toml
Liest besser. Abgelehnt: 200 → 0 von 200 Zeilen; anders gelesen: 0.
KI-generiert: …
$ nameplated eval all
questions: 100.0 % (200 von 200 Fragen als dieselbe Abfrage); Schwelle 90 % – bestanden
bauarten: 100.0 % (500 von 500 Bauarten mit derselben Zeile, Ausnahme oder Rückfrage); Schwelle 95 % – bestanden
dialects: 100.0 % (1000 von 1000 Zeilen gleich gelesen); Schwelle 99 % – bestanden
nameplates: 100.0 % (300 von 300 im schwächsten Feld richtig gelesen); Schwelle 95 % – bestanden
…
Modell: reference:evals
```

```console
$ nameplated record < fakten.json
1.204 Fakten erfasst.
$ nameplated rederive
55.973 Geräte geprüft in 1.0 s: 0 weichen ab (0 früher fällig, 0 später).
```
