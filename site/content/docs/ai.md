+++
title = "AI proposals"
description = "AI proposals in the meter register: a question becomes a query, a profile for ERP exports, a row of Anlage 7, a nameplate read from a photo. nameplate checks, you accept."
weight = 62

[extra]
group = "Understand"
+++

A language model can read some things a rule cannot: a question in your own words, the column
names of an unfamiliar ERP export, a photo of a nameplate. It cannot reliably compute an
*Eichfrist* ([verification period](@/docs/glossary.md#eichfrist)). So nameplate uses a model
only at the edges:

1. **The model proposes**, always in a fixed shape (JSON Schema).
2. **nameplate checks** the proposal with the same rules it checks everything else with: the
   query parser, the import over the whole file, the rows of Anlage 7, the DIN number.
3. **You accept it**, or not. No proposal writes anything to the register.

nameplate computes the Eichfrist, the lot, the plan and the *Befunde* (findings) itself, with
or without a model. **Without a model, nothing is missing except the proposals**: the desk
shows no AI button, and the API answers `501`.

## Setup
```sh
export NAMEPLATE_MODEL=anthropic:claude-sonnet-5-5
export NAMEPLATE_MODEL_KEY_FILE=/run/secrets/anthropic
nameplated serve
```

`NAMEPLATE_MODEL` is `<provider>:<model>`. The providers are `anthropic`, `openai`, `gemini`
and `chat`. Address a model in your own data centre, for example under Ollama or vLLM, as
`openai`: both offer the same Responses API, and without a key the address is enough.

```sh
export NAMEPLATE_MODEL=openai:qwen3.6:35b-a3b
export NAMEPLATE_MODEL_URL=http://127.0.0.1:11434
export NAMEPLATE_MODEL_EFFORT=none         # no reasoning first: faster, and the answer arrives
export NAMEPLATE_MODEL_PROCESSOR=true      # the model runs on your premises
```

`NAMEPLATE_MODEL_EFFORT` (`none`, `minimal`, `low`, `medium`, `high`) tells a model that
reasons before answering how much to reason. A model like Qwen 3 otherwise reasons at length
on every question and fills its answer budget with it. `chat` is for servers that only know
the Chat Completions API; there, reasoning cannot be switched off, and photos are not sent.

An unknown provider or a missing key prevents the start. nameplate writes the key into no
response and no log. All settings are listed under
[Operations](@/docs/operations.md#settings).

To try it without a provider and without a network, use `reference:evals`: a stand-in model
that answers with the reference answers of the eval sets. `just serve-ai` starts the desk with
it on port 8081.

## Asking
Instead of a [query](@/docs/queries.md), write a question and press **✦ Fragen**. The
model writes the query, the parser reads it. If the parser refuses it, the model gets the
refusal and a second attempt. What then stands in the query bar is an ordinary query: you see
it as conditions, change it and share its link.

{{ <shot name="ai-question" alt="The question “Gaszähler, deren Frist 2027 endet” (gas meters whose period ends in 2027) as the query sparte:gas frist:2027, with the AI notice and the devices found" /> }}

If nameplate refuses a query you wrote yourself, the desk offers to ask it as a question.

## Proposing a profile
An export that no profile can read is almost entirely rejected by the
[import](@/docs/erp-import.md#with-a-model). **✦ Profil vorschlagen** has the model write
a profile, code tables included. nameplate then reads the whole file with both profiles and
judges: reads better, the same, worse, or not at all. Worse means: a row the old profile reads,
the new one reads differently or not at all. You download the profile and put it with your
profiles. Nothing is accepted until you read the file with it in the preview.

## A row of Anlage 7
The Eichfrist of a meter comes from a row of MessEV Anlage 7, chosen by its
*[Bauart](@/docs/glossary.md#bauart)* (meter type). A device whose Bauart has no row of
Anlage 7 gets no Eichfrist. On its page, **✦ Zeile vorschlagen** proposes one, with a reason,
or declares the Bauart not subject to verification, or asks back when designation and
manufacturer are not enough.

nameplate checks: the row must be one of Anlage 7, and its *Sparte* (utility) must match the
DIN numbers of the devices of that Bauart. A water meter row for devices with DIN number
`7ELS…` (gas) is a contradiction, and a device with a DIN number is never exempt from
verification. What you accept becomes a
[correction](@/docs/register.md#corrections-instead-of-overwrites) of the Bauart fact.

**Not only meters.** A meter's place often holds other devices too. The smart meter gateway
and its communication adapter are covered by verification law, Anlage 7 Nr. 6.8, but have no
period. Control boxes, CLS modules and routers are not measuring instruments: the model
proposes “nicht eichpflichtig” (not subject to verification) for them. Both kinds stand in the
register without a period, with place, building and history.

## Checking a nameplate
On a device's page, upload a photo of its nameplate. The model reads manufacturer, type,
serial number, *[Kennzeichnung](@/docs/glossary.md#kennzeichnung)* (the verification marking,
e.g. M19), approval and DIN number; whatever it cannot read with confidence, it leaves empty.
nameplate compares each field with the register: **gleich** (same), **weicht ab** (differs),
**nicht gelesen** (not read) or **widersprüchlich** (contradictory: the DIN number names a
different manufacturer than the plate). If the Kennzeichnung differs, the page shows the end
of the period each of the two would give.

{{ <shot name="ai-plate" alt="A nameplate against the register: marking M22 on the plate, M24 in the register, period ending 31.12.2030 instead of 31.12.2032" /> }}

You accept a differing Kennzeichnung or serial number with your initials. It becomes a
correction of the device fact and applies from the date the corrected fact had.

## What the model sees
A model sees only what its task needs. A nameplate shows no person; an ERP export often does.

| Proposal | The model sees | Only as data processor |
|---|---|---|
| Asking | the question, the query grammar, today's date | – |
| Profile | header row, value shapes of each column (`99.99.9999`), the values of the device-type columns, the rejections | the first 20 rows, all rejected values |
| Row | designation, manufacturer and approval of the Bauart, the DIN numbers of its devices, the rows of Anlage 7 | – |
| Nameplate | – | the photo |

A data processor is a model that runs on your premises or for which you have a data
processing agreement. Declare it with `NAMEPLATE_MODEL_PROCESSOR=true` and it sees rows and
photos. Without that declaration the desk does not offer the nameplate check, and the API
answers `403 processor-required`.

## Labelled
Whatever a model wrote appears in the desk in violet, with “✦ KI-Vorschlag”, the model's name
and the notice required by Art. 50 of the EU AI Act: “KI-generiert: Vorschlag eines
Sprachmodells (Art. 50 KI-Verordnung). Prüfe ihn, bevor du ihn übernimmst.” (AI-generated:
a language model's proposal; check it before you accept it.) The API carries the same as
`generated: {model, disclosure}`. An accepted proposal names its origin in the device history:
`ai:nameplate:claude-sonnet-5-5:mk` means: the nameplate check, the model, your initials.

## Measure before you trust
Whether a model is good enough is measured by `nameplated eval` on four sets in `evals/`, with
the same checks as the API:

| Set | Cases | Counted | Threshold |
|---|---|---|---|
| `questions` | 200 questions | the same query as the reference | 90 % |
| `bauarten` | 500 meter types, gateways, control boxes and CLS modules included | the same row, exemption or follow-up question | 95 % |
| `dialects` | 5 exports (Excel, ANSI with tabs, English, pipe, SAP material master) | every row read the same as with the reference profile, none rejected | 99 % |
| `nameplates` | 300 rendered nameplates | every field; the weakest counts | 95 % |

```console
$ NAMEPLATE_MODEL=openai:qwen3:8b NAMEPLATE_MODEL_URL=http://127.0.0.1:11434 \
  NAMEPLATE_MODEL_EFFORT=none nameplated eval questions,bauarten --report result.json
```

Below the threshold, `eval` exits with code 1 and names every miss. The sets are generated,
not collected: no person, no real device. `node evals/make.mjs --plates` regenerates them with
a fixed seed, byte for byte the same. CI measures every set with the stand-in model
`reference:evals`, which must reach 100 %; `--perturbed` gives each case the answer of the
next one and must fail. That proves the measurement measures.

### Measured

| Model | Date | Machine | `questions` | `bauarten` | `dialects` | `nameplates` |
|---|---|---|---|---|---|---|
| `reference:evals` (stand-in) | every CI run | – | 100 % | 100 % | 100 % | 100 % |
| `openai:qwen3.6:35b-a3b` on Ollama, effort `none` | 15 December 2026 | Apple M4 Pro, 48 GiB | 36.0 % ✗ | 55.4 % ✗ | 0.0 % ✗ | 59.3 % ✗ |
| `openai:qwen3:8b` on Ollama, effort `none` | 15 December 2026 | Apple M4 Pro, 48 GiB | 30.0 % ✗ | 33.0 % ✗ | 0.0 % ✗ | 0.0 % ✗ |

Local models without reasoning pass no gate. They write manufacturer codes that do not exist
(`hersteller:LAG` where Landis+Gyr's FLAG is `LGZ`), confuse `befund:` with `status:` and drop
the `zeile:` an Anlage 7 row needs. In `dialects` the 35B model leaves columns unmapped or
invents keys; the 8B model reads three exports wrongly and runs out of time on two. The 8B model
cannot see, so every nameplate is refused; the 35B model reads the serial number and designation
well and the approval number and flag poorly. Without a fixed temperature, `questions` varies
by a few points between runs. The gates catch exactly that, so measure a model before you switch
it on for your team. The reports are in
[`evals/results/`](https://github.com/hupe1980/nameplate/tree/main/evals/results), every miss
and field included; the site build checks that this table matches them.

## The Regelwächter
An Eichfrist is only as good as the wording it relies on. Every step of a
[derivation](@/docs/derivation.md) quotes its provision verbatim, and every quotation names
its source. `nameplate quellen` lists them:

```console
$ nameplate quellen
Mess- und Eichverordnung, § 34 · 9 Zitate
  https://www.gesetze-im-internet.de/messev/__34.html
Mess- und Eichverordnung, Anlage 7 · 32 Zitate
  https://www.gesetze-im-internet.de/messev/anlage_7.html
…
GM-VA SPV, Stand 07.11.2023 (Vollzugsbehörden, über die DAM) · 17 Zitate · PDF, per Prüfsumme
```

Every Monday the *Regelwächter* (rule watcher, `scripts/rule-watch.mjs`) fetches every
source and looks for every quotation in the text, with whitespace and hyphenation evened out.
The GM-VA SPV is a PDF; there it compares the file's checksum. If a quotation has moved, it
opens an issue with the list. The Regelwächter needs no model: it only compares text.

```sh
nameplate quellen --json | node scripts/rule-watch.mjs
```

Exit code `0`: every quotation stands, `1`: one has moved, `2`: a source was unreachable.

## Limits
- At most four proposals at a time (`503 model-busy`), each at most 60 seconds
  (`504 model-timeout`).
- A question has at most 500 characters, a photo at most 8 MiB (JPEG, PNG, WebP).
- [MCP](@/docs/mcp.md) proposes nothing: an assistant reads the register there and brings
  its own model.
- The API for all proposals is under [API](@/docs/api.md#ai-proposals).
