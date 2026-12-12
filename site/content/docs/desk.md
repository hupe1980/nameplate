+++
title = "Desk"
description = "Deadline horizon, Befunde, devices, places, plans, lots, gateways and ERP import: what the desk shows and how to use it with mouse, keyboard and time travel."
weight = 20

[extra]
group = "Get started"
+++

The desk (*Schreibtisch*) is the register's web interface. `nameplated serve` serves it at
the same address as the [API](@/docs/api.md); it reads only through that API and can do
nothing another system could not do as well. The desk speaks German: the labels quoted on
this page are what you see on screen.

## Deadline horizon
{{ <shot name="horizon" alt="Fristenhorizont (deadline horizon) of Stadtwerke Musterstadt" /> }}

The start page, *Fristenhorizont*, counts when the
[Eichfristen](@/docs/glossary.md#eichfrist) (verification periods) of your stock end, per
[Bauart](@/docs/glossary.md#bauart) and year: how many devices are overdue, how many fall
due this year, which have no Frist. The darker a cell, the more devices; the number is always
shown. A sentence above names the largest wave, a row above it the three most urgent
[Befunde](@/docs/findings.md). Every number links to the matching devices as a
[query](@/docs/queries.md): the cell „Musterzähler E3, 2027" opens
`hersteller:XMA bauart:"Musterzähler E3" frist:2027`. The arrow keys move from cell to cell.
If there are committed [plans](@/docs/plans.md), the row „davon geplant" (of which
planned) counts how many of these devices have an open visit.

## Befunde
{{ <shot name="findings" alt="Befunde of Stadtwerke Musterstadt, most urgent first" /> }}

What you have to do, most urgent first: all fourteen [checks](@/docs/findings.md), each
with its count, since when it holds, the first step and the three devices open longest.
„Regel" (rule) unfolds the wording of the provision, „Geräte zeigen" (show devices) opens the
devices. A check that finds nothing still shows, with ○.

## Devices
{{ <shot name="devices" alt="Devices for the query frist:2027 ist:eingebaut -hersteller:EMH" /> }}

One line at the top, a list below. Type a [query](@/docs/queries.md) such as
`frist:2027 sparte:gas -ist:lager` and press Enter; nameplate answers with the number of
devices, the list by due date, and each condition as a chip that ✕ removes. Every row
carries status, Befunde and, if planned, plan and month. The query is in the address
(`/geraete?q=…`), so a link shows the same devices. „Wie frage ich?" (how do I ask?) unfolds
the keys and examples, each a link. If nameplate does not understand a query, it underlines
the spot and suggests the nearest word.

## Device
{{ <shot name="device" alt="A device with verdict, nameplate data, place and derivation" /> }}

At the top the verdict: valid, ending soon, expired, ended early, or no Frist, and why; below
it the device's **Befunde** with provision and first step, and the **plans** in which it has a
visit. Then the **Typenschild** (nameplate data: Bauart, serial number, DIN number,
[Kennzeichnung](@/docs/glossary.md#kennzeichnung), row of Anlage 7), the **place** on the
Stichtag, and **Warum?** (why?): every step of the [derivation](@/docs/derivation.md) with
its provision, whose wording a click unfolds. A check mark shows that the stored Frist
matches a fresh derivation. For a [smart meter gateway](@/docs/glossary.md#smart-meter-gateway),
„Betrieb (imsys)" follows: its last state and the meters it hears.

### What the register knew when
{{ <shot name="device-life" alt="History of a device with one correction" /> }}

The **Lebenslauf** (history) lists every fact about the device, newest first. A correction
replaces nothing: the original stays, struck through, with the correction below it. „So war es
damals" (as it was then) opens the page with the
[Kenntnisstand](@/docs/glossary.md#kenntnisstand) (as-known date) right after that
recording.

The slider above does the same continuously: each step is one recording. Drag it left, and
verdict, nameplate data and derivation show what the register knew at that moment. A notice
at the top tells you that you are in the past.

## Place
A [*Messlokation*](@/docs/glossary.md#melo) (metering location, MeLo) or a site: what is
installed there on the Stichtag, per role, and who was there before. If the place belongs to
a building, the building's other places are listed below.

## Plans
{{ <shot name="plan" alt="A new plan: settings on the left; on the right the figures, visits per month against capacity, and the scenarios" /> }}

On the left the settings of a [plan](@/docs/plans.md), on the right the preview, which
recomputes on every change: devices, visits, months, devices past their Frist, visits per
month against the dashed capacity (red hatching: a month with devices past their Frist), and
the scenarios, each with „Übernehmen" (apply). A draft is saved only with „Als Entwurf
speichern" (save as draft) and committed with your initials. A committed plan shows its
waves, the open visits by plan and by register, the next visits and its
[work requests](@/docs/work-requests.md#on-the-desk).

## Lots
{{ <shot name="lots" alt="Lose: at the top the ones a sample can save, with the latest safe start of testing; below, those only a replacement plan helps" /> }}

The [Lose](@/docs/lots.md) (lots) a sample can save, most urgent first. On your first
visit the page asks for the federal state and replacements per working day and remembers
both in this browser. A lot shows its countdown, the *Losakte* (lot file) to download, its
homogeneity and the form for the *Bescheid* (the authority's decision).

## Gateways
Every gateway [imsys](@/docs/gateways.md) reports: identifier, device in the register,
certificate, last contact and meters heard. The filters at the top, with their counts, show
only unknown gateways, those with certificate issues, silent ones, or those hearing foreign
meters.

## ERP import
{{ <shot name="import" alt="Abgleich: preview of a meter list with four new and seven rejected rows, by reason" /> }}

Here you read an export from your ERP against the register (*Abgleich*). Choose the profile,
drop in the CSV file, and the preview shows what is new, changed, moved, removed, unchanged
or rejected. Rejections are grouped by reason, with column, value and row numbers, so you
can find them in the ERP. Nothing is written until you press **Übernehmen** (apply) with your
initials. What the classes mean and which columns a profile reads is described under
[Abgleich](@/docs/erp-import.md).

## AI proposals
With a [model](@/docs/ai.md) configured, violet buttons marked ✦ appear: **Fragen** (ask)
next to the query, **Profil vorschlagen** (propose profile) in the ERP import, **Zeile
vorschlagen** (propose row) and **Typenschild prüfen** (check nameplate) on a device's page.
What the model proposes appears in a violet box with the model's name and the note
„KI-generiert" (AI-generated); nameplate has already checked it. It is taken over only when
you confirm it with your initials. Without a model, none of these buttons exist.

## Stichtag and Kenntnisstand
The bar below the header sets both [time axes](@/docs/register.md#two-time-axes) for
every page: the [*Stichtag*](@/docs/glossary.md#stichtag) (as-of date) and the
*Kenntnisstand* (as-known date). Both are in the address (`?on=2026-07-01&known_at=…`): a
link shows the recipient exactly what you saw.

## Keyboard
| Key | Effect |
|---|---|
| `⌘K`, `Ctrl+K` or `/` | search: device number, serial number, DIN number, MeLo-ID, site or external identifier; with a colon, a [query](@/docs/queries.md) such as `befund:bald` |
| `Enter` in the „Abfrage" field | the devices for the query |
| `↑ ↓ ← →` | in the deadline horizon, from cell to cell |
| `Home`, `End`, `← →` | on the slider: first recording, now, one step |
| `Tab` | through every control, with visible focus |

## Accessibility and security
The desk meets WCAG 2.2 AA in light and dark mode; a browser test checks every page with
axe. Colour never carries meaning alone: every state has a word and a symbol. Text from facts
always appears as text: record `<script>` as a device number, and you see `<script>`. The
Content Security Policy allows scripts only from the page's own origin and styles only with
the page's nonce; no inline script runs.

The desk speaks German, addresses you informally („du"), and writes dates like 31.12.2026
and numbers like 53.464.
