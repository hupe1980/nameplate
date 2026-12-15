+++
title = "Work requests"
description = "A committed plan becomes work requests for the field service in work-request@1; signed outcomes are recorded as removal, receipt and installation."
weight = 48

[extra]
group = "Understand"
+++

A committed [plan](@/docs/plans.md) says which visit belongs in which month. When you
commit it, nameplate turns every visit into an *Auftrag* (work request) for the field
service, in the open contract `work-request@1` (TMF697). The field service reports back what
it did; nameplate records removal, receipt and installation from that as
[facts](@/docs/register.md). What it cannot record with certainty, it puts in front of a
person.

## What a work request contains
| Field | Content |
|---|---|
| `client_reference` | `nameplate:plan/P-3/0042`; with more than 20 devices per visit `…/0042-2` |
| `site` | the building key when bundled, otherwise the place; the [MeLo](@/docs/glossary.md#melo) when the place is one |
| `cause` | `eichfrist` (scheduled exchange), `rollout` ([iMSys](@/docs/glossary.md#imsys)), `remote-readability`, `maintenance`; plus `P-3` |
| `earliest_date` | the first day of the visit month; for iMSys no earlier than three months after the notice (MsbG § 37 Abs. 2) |
| `due_date` | the earliest Eichfrist of the devices, otherwise the last day of the month |
| `lines` | one line per device, at most 20: exchange or inspection, *Sparte* (utility), number, serial number, DIN number, manufacturer, marking year, and what is to be installed |

A work request carries no address: the register keeps none. The work request is fixed with
the plan and does not change afterwards. Devices whose Bauart has no row in Anlage 7 get no
work request; the plan counts them.

## Shadow mode
Without `NAMEPLATE_WORK_URL` nameplate sends nothing. The work requests are built and visible
on the desk, and `nameplated work export P-3` writes them as JSON Lines. That is how you check
them before a field service receives them.

## Sending
With `NAMEPLATE_WORK_URL` set, a worker sends every ready work request by `POST`, one after
the other:

- with `Idempotency-Key` = `client_reference`: a repeated request creates no second one;
- with a token from your identity provider's client-credentials grant;
- only over `https://`, without redirects; `http://` only to this machine or to a host in
  `NAMEPLATE_ALLOW_HOSTS`, for example inside your own Compose network;
- never twice at once, even when several `nameplated` run against the same database.

| Response | Result |
|---|---|
| `2xx` | `gesendet` (sent); a returned `id` becomes the work order number |
| `400`, `422` | `abgelehnt` (rejected), with the receiver's `detail` as the reason; `422` means another request already exists under this reference |
| `409` | the receiver is still processing the first send: ask again later, which returns its answer |
| `401` | fetch a new token once, then like any other error |
| anything else | retry later, after 1 s, 2 s, 4 s … at most 10 min |

The answers follow the stack's REF-4. For `409`, `429` and `503`, a `Retry-After` in seconds
sets the earliest next attempt, at most one hour. Until a request is sent, the receiver's last
words stay on it.

When you withdraw the plan, its unsent work requests become `zurückgezogen` (withdrawn). Sent
ones are marked "beim Außendienst von Hand stornieren" (cancel manually with the field
service): the contract has no cancellation yet.

## Outcomes
The field service reports every state as a CloudEvent with `dataschema`
`urn:open-utility-stack:work-request:1`, signed under Standard Webhooks, to
`POST /hooks/work-request`. This path has its own listener (`NAMEPLATE_HOOKS_BIND`) that can do
nothing else and may therefore face the network: it checks every delivery's signature first.

- A delivery counts once. The same event id again changes nothing.
- A work request never leaves `erledigt` (done), `teilweise` (partial), `gescheitert`
  (failed) or `storniert` (cancelled); an older report does not overwrite a newer one.
- nameplate does not accept meter readings and does not store them.

For a completed line nameplate records, under the source `work:<client_reference>`:

1. **removal** of the ordered device, when the reported nameplate matches (serial number or
   DIN number, manufacturer),
2. **receipt** of the new device: the Bauart via its approval, otherwise via manufacturer and
   type; the number from the report, otherwise `<FLAG>-<serial number>`,
3. **installation** at the line's place, in the old device's role, on the reported day.

The new device gets its Eichfrist from the marking year; the old one is removed and drops out
of the Befunde. Every fact goes out as an [event](@/docs/events.md). The same report
twice records nothing twice.

## What a person checks
What nameplate cannot record with certainty becomes a **note** on the line and the
[Befund](@/docs/findings.md) (finding) `auftrag`:

| Note | What happened |
|---|---|
| `plate-differs` | the removed device is not the ordered one: no removal recorded |
| `bauart-unknown` | the new device's Bauart is not in the register: no receipt recorded |
| `number-assumed` | the report had no device number: `<FLAG>-<serial number>` assumed |
| `marking-differs` | the reported marking year differs from the register |
| `metrology-concern` | the field service reports a doubt about measurement accuracy |
| `not-recorded` | the register refuses, for example because the place is already occupied |

A doubt about measurement accuracy does not end an Eichfrist by itself: a person decides
(MessEG § 37 Abs. 2). Once you have added what was missing, such as the Bauart,
„Erneut übernehmen" (take over again) re-applies the line from the outcome. „Hinweise
erledigt" (notes settled) closes it with your handle.

## With fieldlink
[fieldlink](https://hupe1980.github.io/fieldlink/) accepts the work requests and reports back.
`just demo` starts both side by side with an identity provider; `just rehearsal` plays through
a plan: two meters, one work request sent twice, one exchange on site, one cancellation. At the
end it checks that every work request arrived once, every line is closed and the new meter is
in the register with its Eichfrist ([Operations](@/docs/operations.md#demo)).

What you should know:

- fieldlink needs the site addresses in its `sites.csv`; nameplate keeps none.
  `nameplated seed --sites` writes invented ones for Musterstadt.
- fieldlink accepts exchange and inspection, from its catalogue electricity only. A repeated
  request gets the first response again (`Idempotent-Replayed`).
- `erledigt` arrives with acceptance, up to two weeks after the visit.
- The work requests of one plan and month become one package for one contractor there.

## On the desk
A committed plan shows its work requests: counts per state to filter by, and for each request
the time window, location, state and completed lines. A work request opens in a side panel
with its lines, notes, outcomes and the request as JSON to copy. In shadow mode a banner at the
top says so. The desk speaks German.

{{ <shot name="plan-work" alt="A plan's two work requests after the field: one completed with an outcome to check, one cancelled" /> }}

## On the command line
| Command | |
|---|---|
| `nameplated work show P-3 [--state ready,sent]` | the work requests of a plan |
| `nameplated work show nameplate:plan/P-3/0042` | one work request with lines and notes |
| `nameplated work export P-3` | the work requests as JSON Lines on stdout |
| `nameplated work receive < ereignis.json` | take an outcome as if it had been delivered |

## In the API
| | |
|---|---|
| `GET /api/v1/plans/{id}/work?state=&after=` | a plan's work requests, counts per state, at most 100 per page |
| `GET /api/v1/work/{reference}` | one work request with document, lines and outcomes |
| `POST /api/v1/work/{reference}/lines/{line}/settle` | notes settled, `{"by": "hu"}` |
| `POST /api/v1/work/{reference}/lines/{line}/retry` | re-apply the line, `{}` |

AI assistants get `plan_work` and `work_request`, read-only ([MCP](@/docs/mcp.md)).

## Settings
| Variable | Meaning |
|---|---|
| `NAMEPLATE_WORK_URL` | the receiver of the work requests; unset: shadow mode |
| `NAMEPLATE_ALLOW_HOSTS` | hosts that may also be reached over `http://`, comma-separated |
| `NAMEPLATE_WORK_TOKEN_URL` | your identity provider's token endpoint |
| `NAMEPLATE_WORK_CLIENT_ID` | the client |
| `NAMEPLATE_WORK_CLIENT_SECRET` / `_FILE` | its secret |
| `NAMEPLATE_WORK_SCOPE` | the scope, if one is required |
| `NAMEPLATE_HOOKS_BIND` | the address for outcomes, for example `0.0.0.0:8280` |
| `NAMEPLATE_WORK_HOOK_SECRET` / `_FILE` | the `whsec_…` key the field service signs with |

`/readyz` shows under `info.work` whether nameplate is sending and how many work requests are
waiting.
