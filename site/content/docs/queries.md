+++
title = "Queries"
description = "One line finds devices: frist:2027 sparte:gas -hersteller:EMH. The same query syntax in the desk, the REST API, the command line and over MCP."
weight = 35

[extra]
group = "Get started"
+++

A query is one line of text that says which devices you want to see:

```text
frist:2027 sparte:gas ist:eingebaut -hersteller:EMH
```

This means: gas meters whose [Eichfrist](@/docs/glossary.md#eichfrist) (verification
period) ends in 2027, that are installed and not made by EMH. The keys and words are German,
and the same line means the same everywhere: in the desk under **Geräte** (and in the address,
`/geraete?q=…`), in the API as `GET /api/v1/devices?q=…`, on the command line as
`nameplated find '…'`, and for an AI assistant in the tool `find_devices`. You can send a link
to a query: whoever opens it sees the same devices.

## The rules
- **A space means and.** Every condition must hold.
- **A comma means or.** `sparte:gas,wasser` is gas or water meters.
- **A leading minus excludes.** `-ist:lager` is the devices not in stock.
- **A word without a colon** searches device number and serial number: `E-0027706`.
- **`*` stands for any number of characters**; otherwise the text must match whole:
  `bauart:Muster*`.
- **Quotes** keep a value with spaces together: `bauart:"Musterzähler E3"`.
- Case does not matter. `ae`, `oe`, `ue` and `ss` are read as umlauts and ß:
  `befund:ueberfaellig` is `befund:überfällig`.
- Without a query you see every device on the books. The list is always sorted by the day
  the Eichfrist falls due, devices without one last.

## The keys
| Key | Values | Example |
|---|---|---|
| `frist:` | a year, a day, a range with `..` (open at one end), `Nm` for the next N months from the [Stichtag](@/docs/glossary.md#stichtag) (1 to 120), `keine` (none) | `frist:2027`, `frist:31.12.2027`, `frist:2027..2029`, `frist:..2026`, `frist:6m`, `frist:keine` |
| `status:` | `gültig` (valid), `läuft-ab` (expiring), `abgelaufen` (expired), `vorzeitig` (ended early), `ohne-frist` (no period), each as of the Stichtag | `status:abgelaufen,vorzeitig` |
| `ist:` | `eingebaut` (installed), `lager` (in stock) | `ist:eingebaut` |
| `sparte:` | `strom`, `gas`, `wasser`, `wärme` (electricity, gas, water, heat), by the row of Anlage 7 | `sparte:wärme` |
| `zeile:` | a row number of Anlage 7; `5.6` also covers `5.6.1`, `5.6.2` | `zeile:6.3` |
| `hersteller:` | the manufacturer's FLAG code | `hersteller:EMH` |
| `bauart:` | the type designation | `bauart:"Musterzähler F16"` |
| `platz:` | a [MeLo](@/docs/glossary.md#melo) ID or a site | `platz:DE99999*` |
| `befund:` | a [Befund](@/docs/findings.md) (finding): `überfällig`, `vorzeitig`, `erp`, `ohne-beginn`, `ohne-grundlage`, `auftrag`, `bald`, `nach-frist`, `lager` | `befund:überfällig` |
| `los:` | a [Los](@/docs/lots.md) (lot) by its id: its members on the Stichtag | `los:<bauart>.2027.0` |
| `plan:` | the number of a committed [plan](@/docs/plans.md) (withdrawn ones too), `ja` for an open visit in a committed plan, `nein` for none | `plan:P-3`, `plan:nein` |

A day is written `31.12.2027` or `2027-12-31`. A range includes both ends:
`frist:2027..2029` runs from 1 January 2027 to 31 December 2029.

## What nameplate read
The answer gives the query as nameplate understood it, and each condition as a German phrase.
In the desk these appear as chips under the field; an ✕ removes a condition. The total sits
above the list, and the list loads more as you scroll.

{{ <shot name="devices" alt="Devices for the query frist:2027 ist:eingebaut -hersteller:EMH, with three chips and the list" /> }}

## When nameplate does not understand a query
nameplate does not guess. It refuses a query it cannot read as a whole, and names the spot
where it stuck and the nearest known word:

```console
$ nameplated find 'frsit:2027'
Abgelehnt (query-invalid): Den Schlüssel „frsit“ gibt es nicht. Es gibt frist, status, ist, sparte, zeile, hersteller, bauart, platz, befund, plan, los. Meintest du „frist“?
  frsit:2027
  ^
```

In the desk the spot is underlined, and a button inserts the suggested word.

{{ <shot name="devices-refused" alt="A refused query: frsit underlined in red, below it the suggestion frist" /> }}

A query has at most 1,000 characters and 20 conditions; a condition has at most 200 values.

## In the API
```console
$ curl -s 'localhost:8080/api/v1/devices?q=befund:vorzeitig&limit=2' | jq -c '{query, total, terms: [.terms[].label], next_cursor}'
{"query":"befund:vorzeitig","total":84,"terms":["Befund Eingebaut, Eichfrist vorzeitig beendet"],"next_cursor":"2025-01-15_015678de-8c10-7b26-a20c-e509714002f1.c64e3c44"}
```

The total appears on the first page only. Fetch the next page with `cursor` and the same
query; a cursor from another query is refused. A refusal is a
[problem](@/docs/api.md#ground-rules) with `position` (the character, from 1) and `hint`:

```json
{ "status": 400, "code": "query-invalid", "position": 1, "hint": "frist",
  "detail": "Den Schlüssel „frsit“ gibt es nicht. Es gibt frist, status, ist, sparte, zeile, hersteller, bauart, platz, befund, plan, los. Meintest du „frist“?" }
```
