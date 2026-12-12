+++
title = "Plans"
description = "Plan meter exchanges: due devices as monthly visits, one visit per building, your team's capacity, scenarios, and progress read from the register."
weight = 47

[extra]
group = "Understand"
+++

A plan spreads the devices of a [query](@/docs/queries.md) over months so that each one
is visited before its [Eichfrist](@/docs/glossary.md#eichfrist) ends and no month has more
visits than your team can handle. nameplate optimises nothing. It follows fixed rules and
shows you the result.

{{ <shot name="plan" alt="A plan for the gas meters whose Eichfrist ends in 2027: 1,648 devices in 1,242 visits over five months, none late, with the scenarios below" /> }}

## What a plan needs
The desk speaks German; the field labels are given as they appear there.

| Field | Meaning |
|---|---|
| Titel | what the plan is for, 1 to 120 characters |
| Anlass | the cause: `turnuswechsel` (scheduled exchange), `imsys` (smart meter rollout), `fernauslesung` (remote reading) or `wartung` (maintenance) |
| Welche Geräte | a query, such as `frist:2027 sparte:gas`; the plan visits those of them installed today |
| Erster Monat | the month of the first visit, `2027-02` |
| Besuche je Monat | the capacity, 1 to 100,000 |
| Zum Vergleich | a second capacity, as a scenario alongside |
| Ein Besuch je Gebäude | on (default): all devices of a building in one appointment, across all utilities |
| Spätestens bis | no device after this day, even if its Eichfrist ends later |
| Ankündigung am | `imsys` only: the day the notices go out |

## How nameplate distributes
1. Devices become visits: one per [building](@/docs/register.md#terms), otherwise
   one per place. A visit's deadline is the earliest Eichfrist of its devices.
2. Visits are ordered by deadline and fill month after month until capacity is reached.
3. If the month of a visit ends after the Eichfrist of one of its devices, that device is
   **nach Frist** (late), with the number of days it is late. A visit that fits in none of the
   120 months is left without a month.

For `imsys`, MsbG § 37 Abs. 2 applies: the *Messstellenbetreiber*
([metering point operator](@/docs/glossary.md#messstellenbetreiber)) must give three months'
notice. The first visit therefore falls in the first full month three months after the notice
day. The plan quotes the provision verbatim.

## Scenarios
Alongside the plan, nameplate computes the same plan unbundled (one visit per place) and, if
you give a second capacity, with that capacity. Each scenario reports devices, visits, months
and devices late. „Übernehmen" (apply) adopts its setting.

## Draft and commit
The preview recomputes on every change and stores nothing. A saved plan is a **draft**
(*Entwurf*): you can change and delete it. **Commit** (*Festschreiben*) computes the plan one
last time against the register's current state, freezes visits and devices, and gives it a
number: `P-1`, `P-2`, … After that the plan never changes, not even through direct database
access. You can only **withdraw** it (*Zurückziehen*), with handle and reason. Commit and
withdrawal carry your handle (1 to 16 characters) and the time.

A plan is a working state, not a fact: it says what you intend, not what happened.

## Progress
A visit is **done** when, after the commit, a removal, a verification, a decommissioning or a
disposal has been recorded for each of its devices. A committed plan shows

- per month (wave): visits, devices, visits done and devices late,
- the open visits at the end of each month, according to the plan and according to the
  register,
- the next 50 open visits with their devices.

Elsewhere in the register a device is **geplant** (planned) when it has an open visit in a
committed plan. The device list shows plan and month, a device's page its plans, the Fristen
horizon the row „davon geplant". `plan:P-3` finds the devices of a plan, `plan:nein` those
without an open visit. An open visit after the Eichfrist of one of its devices is the
[Befund](@/docs/findings.md) (finding) `nach-frist`.

## On the command line
```console
$ nameplated plan new --title "Gaszähler 2027" --scope 'frist:2027 sparte:gas' --start 2027-02 --capacity 250 --compare 150
gebündelt, 250 im Monat        1.648 Geräte   1.242 Besuche    5 Monate      0 nach Frist
Frühester Monat: Februar 2027
Februar 2027        250 Besuche     313 Geräte
März 2027           250 Besuche     363 Geräte
April 2027          250 Besuche     309 Geräte
Mai 2027            250 Besuche     330 Geräte
Juni 2027           242 Besuche     333 Geräte

Szenarien
  gebündelt, 250 im Monat        1.648 Geräte   1.242 Besuche    5 Monate      0 nach Frist
  getrennt, 250 im Monat         1.648 Geräte   1.648 Besuche    7 Monate      0 nach Frist
  gebündelt, 150 im Monat        1.648 Geräte   1.242 Besuche    9 Monate      0 nach Frist
```

`--save` turns this into a draft. `nameplated plan commit <id> --by hu` commits it,
`nameplated plans` lists all plans, `nameplated plan show P-1` shows one. Every command is
listed under [Command line](@/docs/command-line.md).

## In the API
| | |
|---|---|
| `GET /api/v1/plans` | all plans: drafts, committed, withdrawn |
| `POST /api/v1/plans/preview` | the preview for given settings; writes nothing |
| `POST /api/v1/plans` | create a draft |
| `GET`, `PUT`, `DELETE /api/v1/plans/{id}` | read a plan (id or `P-3`), change or delete a draft |
| `POST /api/v1/plans/{id}/commit` | commit, `{"by": "hu"}` |
| `POST /api/v1/plans/{id}/withdraw` | withdraw, `{"by": "hu", "why": "…"}` |

Writes need a JSON body and, with [sign-in](@/docs/sign-in.md), `nameplate:write`;
without sign-in only from this machine, as for the [ERP import](@/docs/erp-import.md#over-http).
A refused setting names its field in `field`, such as `capacity` or `scope`. AI assistants get
`list_plans` and `get_plan`, read-only ([MCP](@/docs/mcp.md)).

## Limits
A plan holds at most 250,000 devices. It assigns no appointments to people; it says which
visit belongs in which month. The [work requests](@/docs/work-requests.md) for it are created
on commit.
