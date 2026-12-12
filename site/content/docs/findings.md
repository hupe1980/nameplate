+++
title = "Findings"
description = "Fourteen checks over register and gateways, most urgent first: expired Eichfristen and certificates, unknown start dates. Each with provision and first step."
weight = 45

[extra]
group = "Understand"
+++

A *Befund* (finding; plural *Befunde*) is something someone has to deal with: a meter still
installed after its [*Eichfrist*](@/docs/glossary.md#eichfrist) (verification period) ran
out, a device whose start date nobody knows. nameplate checks the register on the
[*Stichtag*](@/docs/glossary.md#stichtag) (as-of date) with fourteen checks and orders them
by urgency; five of them watch the operation of the smart meter gateways as
[imsys](@/docs/gateways.md) reports it. Each check quotes the provision that makes it a
Befund, verbatim, and names the first step.

{{ <shot name="findings" alt="Befunde of Stadtwerke Musterstadt: first the installed devices past their Eichfrist" /> }}

## The fourteen checks
The desk speaks German: the titles, steps and severities below are what it shows. The word is
the value for `befund:` in a query.

| | Befund | Word | Provision | First step |
|---|---|---|---|---|
| ■ unzulässig (illegal) | Eingebaut nach Ablauf der Eichfrist | `überfällig` | MessEG § 37 Abs. 1 Satz 1 Nr. 1 | replace now: order removal or re-verification |
| ■ unzulässig | Eingebaut, Eichfrist vorzeitig beendet | `vorzeitig` | MessEG § 37 Abs. 1 Satz 1 Nr. 2 | replace now; if it applies to a lot, check every device of the lot |
| ● Betrieb gestört (operation disrupted) | Zertifikat abgelaufen: das Gateway kann sich nicht mehr verbinden | `zertifikat-abgelaufen` | BSI TR-03109-4 Abschnitt 3.2 | call the gateway administrator: have the certificate renewed |
| ● Betrieb gestört | Gateway seit über 14 Tagen ohne Kontakt | `stumm` | MsbG § 25 Abs. 1 Satz 1 | have it checked on site: power, antenna, WAN |
| ◆ Daten fehlen (data missing) | ERP-Frist weicht von der Herleitung ab | `erp` | MessEV § 34 Abs. 2 Satz 1 | compare the derivation with the ERP |
| ◆ Daten fehlen | Kein Fristbeginn bekannt | `ohne-beginn` | MessEV § 34 Abs. 1 Satz 2 | record the verification, the placing on the market or the marking |
| ◆ Daten fehlen | Bauart ohne Grundlage für eine Eichfrist | `ohne-grundlage` | MessEV § 34 Abs. 1 Satz 1 | record the row of Anlage 7 or the period from the approval |
| ◆ Daten fehlen | Rückmeldung aus dem Feld offen | `auftrag` | MessEG § 37 Abs. 2 Satz 1 Nr. 4 | open the work request, record what is missing, take the line over again or mark it settled |
| ◆ Daten fehlen | Gateway unbekannt: imsys betreibt es, das Register kennt es nicht | `gateway-unbekannt` | MsbG § 25 Abs. 1 Satz 1 | add the gateway to the register or clear up the identifier with imsys |
| ◆ Daten fehlen | Gateway hört fremden Zähler | `fremder-zähler` | MsbG § 25 Abs. 1 Satz 1 | check where the meter is installed |
| ▲ Frist (deadline) | Eingebaut, Eichfrist endet in sechs Monaten | `bald` | MessEG § 37 Abs. 1 Satz 1 Nr. 1 | schedule a replacement or a sample |
| ▲ Frist | Geplanter Besuch nach dem Fristende | `nach-frist` | MessEG § 37 Abs. 1 Satz 1 Nr. 1 | move the visit to an earlier month or draw a new plan |
| ▲ Frist | Im Lager, Eichfrist abgelaufen | `lager` | MessEG § 37 Abs. 1 Satz 1 Nr. 1 | do not install: re-verify first or retire it |
| ▲ Frist | Zertifikat endet in 90 Tagen | `zertifikat-endet` | BSI TR-03109-4 Abschnitt 3.2 | schedule the certificate exchange with the administrator |

In detail:

- **überfällig**: The device is installed on the Stichtag and its Eichfrist has expired.
  A device in stock falls under `lager`.
- **vorzeitig**: The device is installed and its Eichfrist ended early, for example because
  a sample failed a lot (MessEG § 37 Abs. 2).
- **erp**: The last [*Abgleich*](@/docs/erp-import.md#eichfrist-according-to-the-erp) (ERP import)
  brought an Eichfrist from the ERP, and it differs from the one nameplate derives. The ERP's
  value stays a claim: it is compared, never turned into the Frist.
- **ohne-beginn**: The device has no verification, no placing on the market and no
  [*Kennzeichnung*](@/docs/glossary.md#kennzeichnung) (the marking, e.g. M19) recorded, so
  there is no day its Frist starts. Record a verification, the Frist starts with it, and the
  Befund is gone.
- **ohne-grundlage**: A [*Bauart*](@/docs/glossary.md#bauart) (meter type with its
  approval) has neither a row of Anlage 7 nor a period from its approval. The Befund is about
  the Bauart, not about each of its devices. Until the basis is recorded, nameplate gives such
  devices no Frist; the default period of two years („soweit nicht etwas anderes bestimmt
  ist", unless otherwise provided) is a hint for you, not a derivation. If the Bauart is not a
  measuring instrument at all, a control box for example, record it as
  [nicht eichpflichtig](@/docs/register.md#not-subject-to-verification) (not subject to
  verification); then it is no Befund.
- **auftrag**: A field service report on a [*Auftrag*](@/docs/work-requests.md#what-a-person-checks)
  (work request) could not be recorded completely: a different device was removed, the Bauart
  is unknown, there are doubts about measurement accuracy. The Befund is about the device in
  the request and ends when the line is taken over again or marked settled.
- **zertifikat-abgelaufen**, **zertifikat-endet**: The TLS certificate of an active gateway
  has expired or ends within 90 days. Without a valid certificate the gateway cannot connect,
  and no readings arrive.
- **stumm**: imsys has had no contact with an active gateway for more than 14 days.
- **gateway-unbekannt**: imsys operates a gateway whose identifier
  ([DIN 43863-5](@/docs/glossary.md#din-43863-5)) no device in the register carries. The
  Befund is about the identifier, not a device.
- **fremder-zähler**: A gateway hears a meter over wM-Bus that the register has installed
  elsewhere: in another building or, where there is none, at another place. The Befund names
  both places.
- **bald**: The device is installed and its Eichfrist ends within six months after the
  Stichtag. Time enough for a replacement or a sample.
- **nach-frist**: The device is a member of a committed [plan](@/docs/plans.md), and its
  next open visit is in a month that ends after its Frist ends, or in no month at all. The
  Befund holds from the day the plan was committed.
- **lager**: The device is not installed on the Stichtag and its Eichfrist has expired or
  ended early. It may sit in stock like that; installed, it would be `überfällig` at once.

## Derived, not stored
Befunde are derived from the register on every request, like the Frist itself. There is
nothing to close or hide: a Befund ends when the facts that cause it change. Replace a
device, record the removal, and the Befund is gone. A check that finds nothing still shows on
the page, with ○, so you see what was looked for.

Every Befund says **since when** it holds:

| Word | Since |
|---|---|
| `überfällig` | the day after the last day of the Frist |
| `vorzeitig` | the day the Frist ended early |
| `bald` | six months before the due day |
| `erp` | the day of the Abgleich |
| `ohne-beginn`, `ohne-grundlage` | the day the device was received |
| `auftrag` | the day the oldest unsettled field report arrived |
| `nach-frist` | the day the plan was committed |
| `lager` | the day after the Frist ended |
| `zertifikat-abgelaufen` | the day after the certificate expired |
| `zertifikat-endet` | 90 days before the certificate ends |
| `stumm` | the fifteenth day without contact |
| `fremder-zähler` | the receipt of the state that reports it |

Under each check are the three devices (or Bauarten) that have been open longest.

## From a Befund to the devices
Every word is a value for `befund:` in a [query](@/docs/queries.md). `befund:überfällig
sparte:gas` are the overdue gas meters; „Geräte zeigen" (show devices) on the desk opens
exactly that query. In the device list every row carries its Befunde; on a device's page they
stand under the verdict, with provision and first step. The *Fristenhorizont* (the start
page's deadline overview) shows the three most urgent above the numbers.

## On the command line and in the API
```console
$ nameplated findings
Befunde am 02.11.2026: 5.737

■   2.043  Eingebaut nach Ablauf der Eichfrist · seit 01.01.2026
           MessEG § 37 Abs. 1 Satz 1 Nr. 1 · befund:überfällig
           → Sofort tauschen: Das Gerät darf so nicht verwendet werden. Ausbau oder Nacheichung beauftragen.
             E-0027706 · XMA Musterzähler F16 — fällig 31.12.2025, eingebaut in DE9999901234500000000000000023829
…
○       0  ERP-Frist weicht von der Herleitung ab
```

`GET /api/v1/findings` answers with all fourteen checks in this order, each with `code`,
`word`, `severity`, `title`, `rule` (citation and wording), `action`, `query`, `subjects`,
`devices`, `since` and the oldest cases in `oldest`. `code` and `severity` are English
(`expired-installed`, `illegal`); `title` and `action` are German. For AI assistants the
same is `list_findings` ([MCP](@/docs/mcp.md)).
