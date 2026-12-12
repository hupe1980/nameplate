+++
title = "Contract nameplate.rule/1"
description = "One request, one answer, JSON: the nameplate.rule/1 contract gives the same bytes in the browser (WebAssembly), on the command line and in Rust."
weight = 100

[extra]
group = "Integrate"
+++

One request, one answer, UTF-8 JSON. Served by `nameplate rule` (stdin → stdout), by the
WebAssembly export `np_call` and by `nameplate_core::rule::answer`. Keys and codes are
English, display texts German. Unknown keys are refused; a request is at most 64 KiB.

## Requests
```json
{ "op": "eichfrist", "row": "6.3", "start": { "marking": "M19" } }
```

`row` is a row of MessEV Anlage 7. `start` is exactly one of `{"marking": "M19"}` (the
[Kennzeichnung](@/docs/glossary.md#kennzeichnung)), `{"verified": "2010-03-15"}`,
`{"placed_on_market": "2019-05-02"}` or
`{"reverified": {"on": "2024-05-10", "previous_last_day": "2023-12-31", "unused_over_a_year": false}}`.
Instead of `row` you can give `"period": {"years": 6, "basis": "PTB-Zulassung …"}` (or
`months`). Optional: `early_end` `{on, ground}`, `application` `{applied, checked}`,
`extensions`, a list of `{tests_began, years, decided, lot}` in the order of the decisions: a
follow-up extension extends the end the previous one left.

```json
{ "op": "stichprobe", "device": "electricity-induction", "category": "4.1", "size": 4812,
  "years": [2011], "period_years": 16, "capacity_per_day": 60, "state": "NW" }
```

`stichprobe` computes the [sampling](@/docs/sampling.md) plan of a lot. Optional:
`prior_extension_years`, `last_day`, `plan` (`A`, `A2`, `B`), `extension` (`"half"`, 4.3
only), `ptb_lot`, `as_of`.

```json
{ "op": "losnummer", "value": "E19 00057 03-01" }
{ "op": "anlage7" }
{ "op": "quellen" }
```

`anlage7` lists the rows of Anlage 7 that nameplate carries. `quellen` lists every provision
nameplate cites, with its source and every citation verbatim; the
[Regelwächter](@/docs/ai.md#the-regelwachter) uses it every week to check that the quotes
still stand there:

```json
{ "contract": "nameplate.rule/1", "op": "quellen",
  "quellen": [ { "id": "de-messev-14", "title": "Mess- und Eichverordnung, § 14",
                 "url": "https://www.gesetze-im-internet.de/messev/__14.html", "sha256": null,
                 "citations": [ { "rule": "MessEV § 14 Abs. 1 Nr. 2, Abs. 4 Nr. 2",
                                  "quote": "den beiden letzten Ziffern der Jahreszahl …" } ] } ] }
```

A PDF source (the GM-VA SPV) carries, instead of `null`, the SHA-256 of the file nameplate
read.

## Answers
Every answer carries `"contract": "nameplate.rule/1"`, its `op`, the result under the name of
the `op`, and a `derivation`:

```json
{ "value": "2027-12-31",
  "summary": "Die Eichfrist endet am 31.12.2027.",
  "steps": [ { "text": "…", "rule": "MessEV § 34 Abs. 2 Satz 1", "quote": "…",
               "source": "de-messev-34", "inputs": { "arithmetic_end": "2027-12-31" },
               "result": "31.12.2027", "date": "2027-12-31", "inference": false } ],
  "rule_version": { "nameplate": "0.5.0", "metering": "0.36", "MessEG": "2024-10-23",
                  "MessEV": "2024-12-11", "GM-VA SPV": "2023-11-07" } }
```

`value` is always the date of the last dated step.

## Refusals
```json
{ "contract": "nameplate.rule/1",
  "refused": { "code": "marking-unreadable", "field": "start.marking", "message": "…" } }
```

`field` is the path in the request, `message` German and meant for people. Control
characters from the input appear masked and truncated.

| Code | When |
|---|---|
| `request-too-large` | over 64 KiB |
| `request-malformed` | not JSON, not UTF-8, unknown key, wrong type |
| `date-invalid` | not a `YYYY-MM-DD` date |
| `unknown-op` | `op` is none of the five |
| `unknown-row` | not a row of Anlage 7 that nameplate carries |
| `row-or-period` | both or neither of `row` and `period` |
| `marking-unreadable` | the marking cannot be read |
| `marking-year-ambiguous` | a period in months (≥ 12, not whole years) with a marking: the day is missing |
| `year-out-of-range` | a year outside 1900–2200 |
| `period-zero` | a period of zero |
| `disuse-too-short` | disuse claimed, but not longer than a year |
| `ground-unknown` | ground for the early end not 1–5 |
| `extension-invalid` | zero years, or tests began after the extended end |
| `calendar` | a date leaves the calendar |
| `rule-disagreement` | nameplate and `metering` disagree (a bug; never expected) |
| `unknown-device`, `unknown-category`, `unknown-plan`, `unknown-state` | a code not in its list |
| `plan-not-allowed` | plan A or A2 in category 4.2 |
| `half-only-4-3` | `extension` outside 4.3 |
| `category-device` | induction meter outside 4.1, or `ptb_lot` for another device |
| `years-empty`, `years-too-many` | no year, or more than 1,000 |
| `size-zero`, `capacity-zero` | size or capacity zero |
| `lot-too-large` | more than 150,000 devices |
| `last-day-required` | earlier extensions without the current end of the period |
| `losnummer-malformed` | not `X00 Z0000 00-00` |
| `internal` | the answer could not be written (a bug; never expected) |

## WebAssembly
The module imports nothing and exports three functions: `np_alloc(len)`,
`np_free(ptr, len)` and `np_call(ptr, len)`. The answer comes back packed, pointer in the
upper 32 bits, length in the lower. `static/js/rechner.js` of this site is an example.
