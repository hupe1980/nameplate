+++
title = "Derivation"
description = "How nameplate determines a meter's Eichfrist under MessEV § 34, step by step with the statute quoted verbatim, and where it interprets the law."
weight = 50

[extra]
group = "Understand"
+++

Every *Eichfrist* (verification period, see the [glossary](@/docs/glossary.md#eichfrist))
nameplate gives you comes with its *Herleitung*: the steps that produced the date, each with
the provision it rests on, quoted in German as the law reads. This page lists those steps and
the points where nameplate interprets rather than applies the text.

## The steps
1. **The period.** The row of MessEV Anlage 7, or a period from a PTB type approval issued up
   to 2014 (`period`).
2. **The start.** Under MessEV § 34 Abs. 1: the verification, the placing on the market, or the
   *Kennzeichnung* (the conformity marking, e.g. M19; see the
   [glossary](@/docs/glossary.md#kennzeichnung)). For a marking, § 34 Abs. 2 Satz 2 presumes
   that the device was placed on the market in the year of the marking.
3. **The end.** The computed end (BGB §§ 187, 188); for periods of one year or more, the end
   of that calendar year (§ 34 Abs. 2 Satz 1), for shorter ones the end of the month.
4. **Re-verification.** Under § 34 Abs. 1 Satz 3, the new period starts when the old one
   expires if the device was re-verified in time, otherwise on the day of re-verification; a
   year or more out of use does not count.
5. **Extension.** A lot that passed the sampling procedure is extended from the end of the
   year in which testing began (GM-VA SPV 1). A follow-up extension starts at the end of the
   previous one (MessEV § 35 Satz 1).
6. **Application.** Whoever applies for verification at least ten weeks before expiry may keep
   using the device until it is tested (MessEG § 38).
7. **Early end.** MessEG § 37 Abs. 2 Nr. 1–5 end the period immediately.

Each step appears in the answer with its wording. `metering` recomputes the periods under
§ 34 independently; if the two disagree, nameplate refuses with `rule-disagreement` instead
of trusting either.

## Where nameplate interprets
A step that rests on interpretation carries `"inference": true` and, in the calculator, the
badge **Auslegung** (interpretation). These are:

| Where | Interpretation |
|---|---|
| Two digits without "M" | `19` is 2019; two-digit years are read as 1950–2049 |
| Anlage 7 Nr. 5.6.1 | electronic household gas meters without a diaphragm fall under this row |
| Out of use | "nachweislich" (demonstrably) more than a year: the user carries the proof, nameplate takes it as given |
| Lots of up to 50 devices | not eligible for sampling, under any plan (Anhang 2 starts at 51) |
| Safe test start | the formula from replacement, coordination and removal-to-test time is planning, not statute |
| *Losnummer* (lot number) | nameplate reads the year at positions 9–10 in the window 1950–2049 |
| Re-verification after an early end | the new period counts from the day of re-verification (MessEG § 37 Abs. 2) |

## Rule version
Every answer names the code and the texts that produced it: nameplate, `metering`, and MessEG,
MessEV and GM-VA SPV with their dates. When a provision changes, the rule version changes, and
a stored answer shows which version it was computed under.

```console
Regelstand: nameplate 0.5.0 · metering 0.36 · MessEG 23.10.2024 · MessEV 11.12.2024 · GM-VA SPV 07.11.2023
```
