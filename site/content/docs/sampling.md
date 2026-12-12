+++
title = "Sampling"
description = "Compute the sampling procedure under GM-VA SPV for a lot of meters: plan A or B, year spread, latest safe test start, and whether the lot can be saved."
weight = 60

[extra]
group = "Understand"
+++

> The *Eichbehörde* (verification authority) decides. nameplate computes what GM-VA SPV
> prescribes; it does not replace the authority's decision.

This page computes the *Stichprobenverfahren* (sampling procedure, see the
[glossary](@/docs/glossary.md#stichprobenverfahren)) for a lot you describe yourself.

## The question
A *Los* (lot of devices of the same kind, see the [glossary](@/docs/glossary.md#los))
approaches the end of its *Eichfrist*. Can a sample test extend the period, or must every
device be exchanged? And if the sample fails: is there still time for the exchange?

For the lots in your register you do not describe anything: nameplate assembles them on its
own, see [Lose](@/docs/lots.md).

## Inputs
| Input | Meaning |
|---|---|
| `device` | device kind: `electricity-induction`, `electricity-electronic`, `auxiliary`, `gas`, `water`, `heat`, `heat-part` |
| `category` | GM-VA SPV 4.1, 4.2 or 4.3 |
| `size` | devices in the lot (at most 150,000) |
| `years` | marking or verification years of the members; the earliest binds the lot |
| `period_years` | the Eichfrist from Anlage 7 |
| `capacity_per_day` | exchanges per working day |
| `state` | German federal state, for its public holidays (`NW`, `BY`, …) |

## The answer
- **Verdict:** `savable`, `too-late` (the as-of date lies after the latest safe test start),
  `not-savable` (replacing the lot alone takes longer than the time left) or
  `not-sampleable` (year spread exceeded, lot too small, plan not allowed).
- **Plan:** A (single, Anhang 2 Tabelle 1), A double (Tabelle 2) or B (by variables,
  Anhang 3, with p = 5(tᵢ−1)/(tᵢ+T) %).
- **Latest safe test start:** the end of the period, minus the replacement of the whole lot in
  working days (Monday to Friday without the state's public holidays), minus one month of
  coordination between authorities, minus the time from removal to test (six months for
  electricity, 28 days otherwise).
- **Best window:** from the earliest application (two years before expiry, MessEV § 35) up to
  the latest safe test start, in the latest year that yields the longest extension.

## Example
4,812 Ferraris (induction) meters marked 2011, period 16 years, 60 exchanges a day in North
Rhine-Westphalia:

```console
$ nameplate stichprobe --device electricity-induction --category 4.1 --size 4812 \
    --years 2011 --period-years 16 --capacity-per-day 60 --state NW
Spätester sicherer Prüfbeginn: 09.02.2027. Die Entscheidung trifft die Eichbehörde.
```

The latest safe test start is 9 February 2027. Plan A, Nr. 7: 125 meters, Ac 5, Re 6. Testing
begun in 2026 extends the lot to 31 December 2031, testing begun in 2027 to 31 December 2032.

[Open in the calculator](@/calculator.md)
