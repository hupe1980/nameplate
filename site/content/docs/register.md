+++
title = "Register"
description = "The meter inventory as facts: meter type, device, place, installation. Two time axes, corrections instead of overwrites, and every device's Eichfrist with its derivation."
weight = 40

[extra]
group = "Understand"
+++

A *[Messstellenbetreiber](@/docs/glossary.md#messstellenbetreiber)* (metering point operator)
must know for every meter until when it may be used. The answer depends on things that arrive
over years and from many systems: meter type, marking, installation, re-verification, sampling
lot, replacement. And on mistakes in them that surface later. The register `nameplated` keeps
all of this as **facts** and derives from them every device's
*[Eichfrist](@/docs/glossary.md#eichfrist)* (verification period), with the same
[rule](@/docs/derivation.md) as the calculator.

## Terms
| Term | What it is |
|---|---|
| ***Bauart*** (meter type) | Manufacturer (FLAG code under DIN 43863-5, e.g. `EMH`) and type designation, plus the row of Anlage 7, a period from a PTB type approval, or [not subject to verification](#not-subject-to-verification) |
| **Device** | One instance of a Bauart: serial number, the operator's device number, optionally the DIN 43863-5 identification number, *[Kennzeichnung](@/docs/glossary.md#kennzeichnung)* (marking, `M19`) and identifiers from other systems |
| **Place** | Where a device is installed: a metering location (*[MeLo](@/docs/glossary.md#melo)* ID, 33 characters) or a location key of your own, for example for water and heat meters without a MeLo |
| **Building** | A key that groups the places of one house, for example the ERP's connection object (SAP `HAUS`): 1 to 64 characters from letters, digits and `-_./`, never an address. A [plan](@/docs/plans.md) visits a building once |
| **Installation** | A device at a place in a role: `meter`, `gateway`, `transformer`, `auxiliary` or `control`. Per place and role, at most one device is installed on any given day |
| **Fact** | Something that happened, as the register learned it |

## Facts
Everything arrives as a fact in the contract `nameplate.fact/1`, singly or as a list of at most
10,000. Every fact has:

| Field | Meaning |
|---|---|
| `id` | A UUID you assign (preferably v7); the same fact twice is not an error, a different one under the same id is |
| `effective` | The day it happened: the **[Stichtag](@/docs/glossary.md#stichtag)** (as-of date) axis |
| `recorded_at` | When the register learned it: the **[Kenntnisstand](@/docs/glossary.md#kenntnisstand)** (as-known) axis; forward only |
| `source` | Who says so: initials, a system, a command, never a name or an address |
| `kind` | What happened, with its own fields |

There are eleven kinds:

| `kind` | Fields | Meaning |
|---|---|---|
| `bauart-recorded` | `bauart`, `flag`, `designation`, `row`, `period` or `exempt`, `approval` | a Bauart and its period |
| `device-received` | `device`, `bauart`, `serial`, `number`, `din`, `marking`, `verified`, `placed_on_market`, `external_ids` | a device arrives in stock |
| `installed` | `device`, `place`, `role`, `building` | installed; `building` is optional and applies to the place until a later installation names another |
| `removed` | `device` | removed |
| `eichung` | `device`, `unused_over_a_year` | re-verified (MessEV § 34 Abs. 3); if no other start of the period is known, the period starts with it |
| `eichung-applied` | `device`, `checked` | verification applied for (MessEG § 38) |
| `lot-extended` | `device`, `tests_began`, `years`, `decided`, `lot` | sampling lot passed (GM-VA SPV) |
| `early-end` | `device`, `ground` | period ended early (MessEG § 37 Abs. 2 Nr. 1–5) |
| `retired` | `device` | taken out of service |
| `disposed` | `device` | disposed of; its device number becomes free |
| `corrected` | `corrects`, `replacement` | corrects an earlier fact, or withdraws it |

```json
{ "id": "0193f1d2-7c4a-7b21-9e3a-5c1d2e3f4a5b",
  "recorded_at": "2026-11-02T09:14:00Z", "effective": "2026-10-30",
  "source": "sap", "kind": "installed",
  "device": "0126ad18-c250-71a8-8612-173bf5d1682b",
  "place": "DE9999901234500000000000000012850", "role": "meter" }
```

## Two time axes
Every question to the register has two dates. The **Stichtag** asks what held on a day:
“What was installed on 1 July?” The **Kenntnisstand** asks what the register knew at a point
in time: “What would we have answered on 1 July?” Without either, the register answers for
today with everything it knows.

The difference matters as soon as something is recorded late or corrected. An installation
on 30 October, recorded on 2 November, was already true on 31 October but not yet known.
Whoever sent out a list on 31 October can reproduce exactly that list with the Kenntnisstand.

## Corrections instead of overwrites
Nothing in the register is changed or deleted. A mistake is fixed with `corrected`: the new
fact names the old one and brings its replacement, or none if the old one should never have
been recorded. The original stays visible in the device history, struck through, with the
time of the correction next to it.

```json
{ "id": "…", "recorded_at": "2017-09-19T11:04:00Z", "effective": "2017-03-10",
  "source": "pruefung", "kind": "corrected", "corrects": "<id of the fact with M16>",
  "replacement": { "kind": "device-received", "…": "…", "marking": "M17" } }
```

A correction must keep the kind of its original (`correction-kind`); an installation cannot
become a removal.

## Identity
A device is the same device if FLAG and serial number are equal. On top of that the register
checks:

- The operator's **device number** is unique among all devices that are not disposed of;
  after `disposed`, a new device may carry it.
- The **identification number** under [DIN 43863-5](@/docs/glossary.md#din-43863-5) is
  unique, and its FLAG and serial number must match the device's
  (`identification-mismatch`). nameplate reads the production block as a byte in two hex
  digits (`00`–`FE`) and stores it in upper case without spaces: `1 emh 0a 12345678` becomes
  `1EMH0A12345678`.
- **Identifiers from other systems** (`{"owner": "sap", "kind": "equipment", "id": "4000005308"}`)
  are unique per owner, kind and value; at most 16 per device.

If something does not fit, the register refuses and says why. It never silently merges two
records and never guesses which one is right.

## A device's period
With every fact, the register re-derives the Eichfrist of the affected device and stores it
with a digest of its inputs and the **rule version**: which version of nameplate, `metering`,
MessEG, MessEV and GM-VA SPV produced it. The device page recomputes it on every visit and
shows whether the stored period still holds.

When the rule changes, for example with a new version of the MessEV,
`nameplated rederive` recomputes every period. Without `--apply` it only reports how many
devices would change and in which direction (`55.973 Geräte geprüft in 1.0 s: 0 weichen ab (0 früher
fällig, 0 später)`: 55,973 devices checked, none differ, none due earlier or later); with
`--apply` it writes.

| State | Meaning |
|---|---|
| `valid` | the period is running, with more than two calendar years left |
| `expiring` | it is in its last two calendar years: plan sampling or replacement now (an application is possible from two years before expiry, MessEV § 35) |
| `expired` | the last usable day has passed |
| `ended-early` | it ended early (MessEG § 37 Abs. 2) |
| `no-frist` | the Bauart has no period (e.g. smart meter gateway), is not subject to verification, or no start of the period is known; the reason is given |

## Not subject to verification
Not everything at a meter place is a measuring instrument: control box, CLS modem, ripple
control receiver. Record such a Bauart with `exempt` instead of `row` or `period`, and the
reason in one sentence:

```json
{ "kind": "bauart-recorded", "bauart": "…", "flag": "XMC", "designation": "Steuerbox S1",
  "exempt": "Steuerbox, kein Messgerät" }
```

Their devices stand in the register like any other: history, place in the role `control` or
`auxiliary`, building, plans. They have no period and are not a *Befund* (finding) `ohne-grundlage`.

Instrument transformers, by contrast, are subject to verification, only without a time limit
(Anlage 7 Nr. 6.6): a Bauart with `row` 6.6, installed in the role `transformer`, state
`no-frist`. A SIM card is not a device at a place; its ICCID is an external identifier on the
modem or gateway (`{"owner": "mobilfunk", "kind": "iccid", "id": "…"}`), and search finds the
device by it.

## Refusals
Every refusal has a code, the field and a German sentence. The most important:

| Code | When |
|---|---|
| `fact-malformed`, `date-invalid` | not a valid fact |
| `fact-known` | a different fact already exists under this id |
| `recorded-backwards` | `recorded_at` is before the most recently recorded fact |
| `bauart-unknown`, `device-unknown` | refers to something not (yet) recorded |
| `device-known`, `number-taken`, `identification-taken`, `external-id-taken` | the identity already belongs to another device |
| `identification-mismatch` | DIN number and device do not match |
| `slot-taken` | the role at this place is occupied on this day |
| `building-malformed` | the building key is empty, too long or contains spaces or other characters, such as an address |
| `device-in-two-places` | the device is still installed elsewhere |
| `before-receipt`, `removal-before-installation` | a date before what it presupposes |
| `device-retired`, `device-disposed` | the device is out of service or disposed of |
| `correction-unknown`, `correction-kind` | the correction names no known fact, or changes its kind |
