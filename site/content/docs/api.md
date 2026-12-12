+++
title = "API"
description = "The register's REST API: query devices, read Befunde, places, horizon and search, record facts, compute plans. OpenAPI 3.1, JSON, RFC 9457 errors."
weight = 70

[extra]
group = "Integrate"
+++

Everything the [desk](@/docs/desk.md) shows comes through this API, and nothing
beyond it: what the desk can do, your system can do too. The OpenAPI 3.1 description is served
at `/api/v1/openapi.json` and lives in the repository at `services/nameplated/openapi.json`;
generate clients from it.

## Ground rules
- **Two time axes.** Every read takes `on` (the [*Stichtag*](@/docs/glossary.md#stichtag),
  as-of date, `YYYY-MM-DD`, default today in Berlin) and, where it makes sense, `known_at`
  (the [*Kenntnisstand*](@/docs/glossary.md#kenntnisstand), as-known date: RFC 3339, or a
  day, which then means 23:59:59 Berlin time). Every answer says under `as_of` what it holds
  for.
- **Codes in English, sentences in German.** Field names and codes are stable and English;
  text for people (`summary`, `detail`, the steps of a derivation) is German.
- **Errors per RFC 9457.** `application/problem+json` with `status`, a stable `code` and a
  German `detail`:

  ```json
  { "status": 404, "code": "device-unknown",
    "detail": "Zu diesem Schlüssel ist kein Gerät erfasst." }
  ```

  If an error concerns a field of the request, `field` names it, for example `capacity` or
  `scope`.

- **Bearer tokens**, when [sign-in](@/docs/sign-in.md) is set up: `nameplate:read` to
  read, `nameplate:write` to write. Without sign-in, loopback only.

## Reading
| Request | Answer |
|---|---|
| `GET /api/v1/devices/{key}` | one device with nameplate data, place, Frist, derivation and history. `key` is the UUID, the device number, the DIN number or an external identifier |
| `GET /api/v1/places/{key}` | what is installed at a [MeLo](@/docs/glossary.md#melo) or a site, who was there before, its building and the building's other places |
| `GET /api/v1/devices?q=` | the devices for a [query](@/docs/queries.md), by due date; page with `cursor` and `limit` (at most 500) |
| `GET /api/v1/findings` | the [Befunde](@/docs/findings.md) on the Stichtag: all fourteen checks, most urgent first |
| `GET /api/v1/horizon` | per Bauart: overdue, without a Frist, due this year and in each of the eight following years; in `totals.planned` how many of them are planned |
| `GET /api/v1/plans`, `GET /api/v1/plans/{id}` | the [plans](@/docs/plans.md); a single one with waves and progress |
| `GET /api/v1/plans/{id}/work`, `GET /api/v1/work/{reference}` | a plan's [work requests](@/docs/work-requests.md#in-the-api); a single one with lines and field reports |
| `GET /api/v1/gateways?filter=` | the [gateways](@/docs/gateways.md) as imsys last reported them, with the register alongside; `filter` is `all`, `unknown`, `certificate`, `silent` or `foreign` |
| `GET /api/v1/lots`, `GET /api/v1/lots/{id}` | the [Lose](@/docs/lots.md) (lots) with the latest safe start of testing; `land` and `capacity` are required. `…/losakte.csv` is the lot file |
| `GET /api/v1/search?q=` | one identifier, exact, not fuzzy: device before place |
| `GET /api/v1/events` | the [events](@/docs/events.md) as a feed, with `cursor` and `limit` |

```console
$ curl -s 'localhost:8080/api/v1/devices?q=befund:vorzeitig&limit=2' | jq -c '.items[]'
{"device":"01635f14-0a78-73e3-993e-b5fadd77b7a7","number":"E-0009017","flag":"XMB","bauart":"Beispielzähler eHZ-B","row":"6.3","due":"2025-01-04","status":"ended-early","place":"DE9999901234500000000000000007729","role":"meter","findings":["ended-early-installed"]}
{"device":"015678de-8c10-7b26-a20c-e509714002f1","number":"E-0045371","flag":"XMA","bauart":"Musterzähler E3","row":"6.3","due":"2025-01-15","status":"ended-early","place":"DE9999901234500000000000000039008","role":"meter","findings":["ended-early-installed"]}
```

The answer gives the query in `query` as nameplate read it, its conditions in `terms`, and on
the first page the total count in `total`. A page ends with `next_cursor` as long as there is
more; send it back as `cursor` with the same query. The cursor is a key (due date and device),
not a page number: what is added meanwhile moves no row to another page. A query nameplate
cannot read is a `400 query-invalid` with `position` and `hint`. Every query runs read-only
for at most ten seconds; nameplate cancels anything slower and answers `503 query-too-slow`.
Asking again does not help then; a narrower query does.

### One device
```console
$ curl -s localhost:8080/api/v1/devices/E-0005308 | jq '.frist | del(.steps)'
{
  "status": "expired",
  "due": "2025-12-31",
  "last_day": "2025-12-31",
  "usable_through": "2025-12-31",
  "ended_early_on": null,
  "period": "8 Jahre",
  "row": "6.3",
  "summary": "Die Eichfrist endet am 31.12.2025.",
  "reason": null,
  "digest": "d8d29a702f0def55956b7d7df954541abef82d3f500a1b0b2f983b19508f949e"
}
```

`ended_early_on` is the day a Frist ended early (MessEG § 37 Abs. 2). `findings` names the
device's [Befunde](@/docs/findings.md). `reason` says why there is no Frist (the Bauart sets
none, as for a [smart meter gateway](@/docs/glossary.md#smart-meter-gateway), or no start
is known); `due` is then `null`. `steps` holds the [derivation](@/docs/derivation.md): per
step `text`, `rule`, `quote` (the wording), `result` and `inference`. `cache_matches` says
whether the stored Frist matches a fresh derivation. `history` is the device's history,
corrections included.

## Writing
```http
POST /api/v1/facts
Content-Type: application/json
```

The body is one [fact](@/docs/register.md#facts) `nameplate.fact/1` or a list of at most
10,000 (16 MiB). Either all are recorded or none; a rejection names the index of the first
rejected fact and its field.

```console
$ curl -s localhost:8080/api/v1/facts -H 'content-type: application/json' --data-binary @fakten.json
{"recorded":1204,"already_recorded":0}
```

| Answer | When |
|---|---|
| `201` `{"recorded", "already_recorded"}` | at least one fact was new |
| `200` same shape | nothing was new: a repeated batch |
| `422` with `index` and `field` | a fact was rejected, e.g. `device-known`, `recorded-backwards`; nothing was recorded |
| `400` `body-malformed` | not UTF-8 or not JSON |
| `401`, `403` | with sign-in: no valid token, or only `nameplate:read` |
| `403` `host-refused` | without sign-in: the `Host` header is not `localhost`, `127.x` or `::1` |
| `413` `request-too-large` | over 16 MiB |
| `415` `media-type-unsupported` | not `application/json` |

```json
{ "status": 422, "code": "device-known", "detail": "Ein Gerät XMA mit der Seriennummer 10005308 ist schon erfasst.",
  "index": 1, "field": "serial" }
```

Without sign-in, `application/json` and the `Host` check together protect against cross-site
requests and DNS rebinding: a foreign web page cannot slip in a fact. With sign-in, the token
protects.

**Safe to retry.** The same fact under the same `id` again is not an error: if a connection
broke and you do not know whether your batch arrived, send it again. A different fact under
an `id` already taken is rejected (`fact-known`).

You do not take over a whole ERP export as facts but as a file: `POST
/api/v1/imports/preview` shows what would change, `POST /api/v1/imports` takes it over. Both
take the file as `text/csv`, and `GET /api/v1/profiles` lists the profiles; the rules are under [Abgleich](@/docs/erp-import.md#over-http).

You compute a [plan](@/docs/plans.md#in-the-api) with `POST /api/v1/plans/preview`, create
it as a draft with `POST /api/v1/plans`, change it with `PUT /api/v1/plans/{id}` or delete it with
`DELETE`, commit it with `POST /api/v1/plans/{id}/commit` and withdraw it with `POST …/withdraw`.
`POST /api/v1/lots/{id}/bescheid` records the *Bescheid* (the authority's decision) on a
[Los](@/docs/lots.md#decision), for all members in one go. `POST …/lines/{line}/settle`
settles notes on a [work request](@/docs/work-requests.md#in-the-api); `POST …/lines/{line}/retry`
applies a line again once a person has recorded what was missing. The same rules for
sign-in, `Host` and JSON apply to all of them.

Every newly recorded fact becomes an [event](@/docs/events.md)
`de.nameplate.fact.recorded`; if it moves a Frist, `de.nameplate.frist.changed` follows. Read
both from the feed `GET /api/v1/events` or receive them as webhooks.

## AI proposals
With a [model](@/docs/ai.md) configured, the register proposes what a person then takes
over. nameplate has already judged every proposal, and each carries
`generated: {model, disclosure}`; none writes anything. The same rules for `Host` and media
type apply as for writing.

| Request | Body | Answer |
|---|---|---|
| `GET /api/v1/proposals` | – | `{model, processor, kinds}`: what this model can do |
| `POST /api/v1/proposals/query` | `{"question": "…"}`, at most 500 characters | the query and its conditions |
| `POST /api/v1/proposals/profile?profile=P` | the export as `text/csv` | the profile as TOML, verdict `better`, `same`, `worse` or `invalid`, rows before and after |
| `POST /api/v1/proposals/bauart` | `{"bauart": "…"}` | a row of Anlage 7, an exception or a follow-up question, verdict `fits`, `contradicts` or `unknown` |
| `POST /api/v1/proposals/plate?device=G` | the photo as `image/jpeg`, `image/png` or `image/webp`, at most 8 MiB | each field `equal`, `differs`, `unread` or `inconsistent`, the end of the Frist with both markings |
| `POST /api/v1/proposals/bauart/confirm` | `{"bauart", "row", "by"}` | `201`: the correction of the Bauart fact |
| `POST /api/v1/proposals/plate/confirm` | `{"device", "marking" or "serial", "by"}` | `201`: the correction of the device fact |

A confirmed correction names `ai:<kind>:<model>:<initials>` as its source and applies from
the day of the corrected fact.

| Answer | When |
|---|---|
| `501` `model-unconfigured` | no `NAMEPLATE_MODEL`: nameplate works without one |
| `403` `processor-required` | a photo, but the model is not declared a data processor |
| `422` `question-unanswered` | the second attempt still gave no readable query |
| `502` `model-answer-invalid`, `model-refused` | the answer did not have the required shape, or the provider refused |
| `503` `model-busy` | four proposals are already in progress |
| `504` `model-timeout` | no answer within 60 seconds |
