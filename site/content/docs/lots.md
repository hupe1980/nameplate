+++
title = "Lots"
description = "Which lots of meters the GM-VA SPV sampling procedure can save and by when testing must begin: assembled from the register, with lot file and decision."
weight = 55

[extra]
group = "Understand"
+++

> The *Eichbehörde* (verification authority) decides. nameplate computes what GM-VA SPV
> prescribes; it does not replace the authority's decision.

A *Los* (lot, see the [glossary](@/docs/glossary.md#los)) of meters of the same kind
approaches the end of its *Eichfrist*. A passed [sample test](@/docs/sampling.md) extends
it by years; start too late and you exchange every meter. Under **Lose**, nameplate assembles
the lots from the register itself and shows, for each, the latest safe test start as a
countdown.

{{ <shot name="lot" alt="A lot of 3,134 electronic meters: savable, latest safe test start 19.03.2027, best start up to then, extended to 31.12.2029" /> }}

## What a lot is
A lot is the devices that, on the *Stichtag* (as-of date, see the
[glossary](@/docs/glossary.md#stichtag)),

- are on the books and installed,
- share the same *Bauart* (manufacturer, type, approval),
- have an Eichfrist ending in the same year, not early, and
- have been extended by sampling the same number of times.

The device kind follows from the row of Anlage 7: Nr. 6.1 and 6.2 induction meters, 6.3 to 6.5
electronic meters, 5.5.1 and 5.5.2 water, 5.6.1 to 5.6.5 and 5.6.8 gas, 7.1 and 7.2 heat. For
other rows nameplate knows no sampling procedure; the list says how many devices that
concerns. Devices in stock or with an early-ended period belong to no lot; a lot's page says
how many of them there are.

## The list
You state your federal state once (its public holidays are not working days) and the
exchanges per working day; the desk remembers both. At the top are the **savable** lots, the
one with the earliest safe test start first; below them the lots only an exchange plan can
help: too late, not savable, or not eligible for sampling (50 devices or fewer).

## A lot
- **Latest safe test start** (*Spätester sicherer Prüfbeginn*), with the days left: late
  enough that a failed lot can still be exchanged in time.
- **Best test start** and the extension each starting year yields.
- **Sample**: plan, size, Ac and Re from the GM-VA SPV tables.
- **Category**: 4.1 for mechanical meters and electronic ones before 2019, otherwise 4.2; both
  are marked *angenommen* (assumed). If the Bauart has passed a qualification procedure, you
  choose 4.3.
- **Homogeneity**: what nameplate checked (Bauart and approval, end of period, earlier
  extensions, year spread) and what only you can check: revision, software version, measuring
  range, error limits, test points.
- The members' **earlier lot numbers** and the [derivation](@/docs/derivation.md), every
  provision quoted verbatim.

"Geräte zeigen" (show devices) opens the members as the query `los:<id>`; each member's page
links back to its lot.

## Lot file
"Losakte (CSV)" downloads the members the way the testing laboratory needs them for the
application: one row per device, sorted by serial number, with device number, serial number,
manufacturer, type, approval, year, end of period, previous extension, earlier lots and
metering location. It is semicolon-separated UTF-8 with a BOM, so Excel opens it with umlauts
intact. Buildings and external identifiers are not in it. A cell that starts with `=`, `+`,
`-` or `@` gets a `'` in front, so no spreadsheet reads it as a formula.

## Decision
When the authority's *Bescheid* (decision) arrives, you record it once on the lot: date of the
decision, year testing began, extension in years, *Losnummer* and your initials. nameplate
writes one extension (`lot-extended`) per device in a single step, all or none, with the
source `bescheid:<initials>`. Each period moves by the same rule as a single extension, and
the lot reappears in the list with its new end of period.

If the lot has changed since the page was loaded, because a device was removed or a new one
installed, nameplate refuses (`lot-changed`). Reload and check again. Like every write,
nameplate accepts the decision only from this machine.

## On the command line and in the API
```console
$ nameplated lots --land NW --capacity 60
Lose am 02.11.2026 · NW · 60 Wechsel pro Arbeitstag
Die Entscheidung trifft die Eichbehörde.

XMB Beispielzähler eHZ-B · Fristende 31.12.2027 · 3.134 Geräte · Kategorie 4.2 · rettbar
   Spätester sicherer Prüfbeginn: 19.03.2027 (in 137 Tagen)
   Bester Prüfbeginn: 01.01.2027–19.03.2027 → verlängert bis 31.12.2029
   los:0125f6a1-8c00-71bb-94d8-d101b5b9c34d.2027.0
…
$ nameplated lot 0125f6a1-…2027.0 --land NW --capacity 60 --losakte los.csv
```

`GET /api/v1/lots?land=NW&capacity=60`, `GET /api/v1/lots/{id}`,
`GET /api/v1/lots/{id}/losakte.csv` and `POST /api/v1/lots/{id}/bescheid`
([API](@/docs/api.md)); for AI assistants `list_lots` and `get_lot`
([MCP](@/docs/mcp.md)), read-only.
