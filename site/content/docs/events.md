+++
title = "Events and webhooks"
description = "What happens in the register, as CloudEvents: pull them from a feed or receive them as signed Standard Webhooks, in order and without loss."
weight = 80

[extra]
group = "Integrate"
+++

Your ERP should learn when a meter's [Eichfrist](@/docs/glossary.md#eichfrist) changes,
without querying the whole estate every night. For that the register writes an event for every
fact, in the same transaction as the fact: no fact without an event, no event without a fact.
You pull them (**feed**) or have them sent to you (**webhook**), whichever your system handles
better.

## The events
Every event is a [CloudEvent 1.0](https://cloudevents.io) in structured JSON format. `source`
is `urn:nameplate:register`, `id` a UUIDv7, `subject` the device concerned (`device/<uuid>`)
or the [Bauart](@/docs/glossary.md#bauart) (`bauart/<uuid>`).

| `type` | When | `data` |
|---|---|---|
| `de.nameplate.fact.recorded` | a fact was recorded, corrections included | the fact itself, as [`nameplate.fact/1`](@/docs/register.md#facts) |
| `de.nameplate.frist.changed` | a device's Eichfrist moved: due date, last day or status | before, after, rule version and cause |

A fact that moves no Eichfrist (an installation, a removal) brings only `fact.recorded`. A
batch that arrives a second time brings none: nothing new was recorded. A new rule, applied
with `nameplated rederive --apply`, brings one `frist.changed` for every device whose Eichfrist
it moves, with `"cause": {"kind": "rederive"}`.

```json
{ "specversion": "1.0", "id": "019af5c2-6a40-7d2e-9a3c-2b1f0e6d4c11",
  "source": "urn:nameplate:register", "type": "de.nameplate.frist.changed",
  "subject": "device/0126ad18-c250-71a8-8612-173bf5d1682b", "time": "2026-11-02T09:14:00Z",
  "datacontenttype": "application/json",
  "dataschema": "https://hupe1980.github.io/nameplate/schemas/events/v1/de.nameplate.frist.changed.json",
  "data": {
    "device": "0126ad18-c250-71a8-8612-173bf5d1682b", "number": "E-0015034", "on": "2026-11-02",
    "before": { "due": "2026-12-31", "last_day": "2026-12-31", "status": "expiring" },
    "after":  { "due": "2031-12-31", "last_day": "2031-12-31", "status": "valid" },
    "rule_version": { "nameplate": "0.5.0", "metering": "0.36", "MessEG": "2024-10-23",
                      "MessEV": "2024-12-11", "GM-VA SPV": "2023-11-07" },
    "cause": { "kind": "fact", "fact": "0193f1d2-7c4a-7b21-9e3a-5c1d2e3f4a5b" } } }
```

`before` is `null` when the device has only just been recorded; `after` is `null` when its
receipt was retracted. `on` is the day in Berlin on which both states hold. The JSON Schemas
are under
[`/schemas/events/v1/`](https://hupe1980.github.io/nameplate/schemas/events/v1/de.nameplate.frist.changed.json).

## Pull: the feed
```console
$ curl -s 'localhost:8080/api/v1/events?limit=100'
{ "items": [ { "specversion": "1.0", … }, … ], "next_cursor": "42" }
$ curl -s 'localhost:8080/api/v1/events?cursor=42'
```

Events come in the order they were recorded and never change. Store `next_cursor` after you
have processed a page, and ask with it next time: that way you read every event exactly once.
On the last page, `next_cursor` is the position to ask from again. `limit` is between 1 and
500, default 100.

## Delivered: webhooks
```sh
export NAMEPLATE_WEBHOOK_URL=https://erp.example/hooks/nameplate
export NAMEPLATE_WEBHOOK_SECRET="whsec_$(openssl rand -base64 32)"   # or …_SECRET_FILE
nameplated serve
```

Your receiver needs the same value. `nameplated serve` sends each event on its own as a `POST`
with `Content-Type: application/cloudevents+json`, signed under
[Standard Webhooks](https://www.standardwebhooks.com):

| Header | Content |
|---|---|
| `webhook-id` | the CloudEvent's `id`; this is how you recognise a retry |
| `webhook-timestamp` | Unix seconds |
| `webhook-signature` | `v1,<Base64 of HMAC-SHA256 over "<id>.<timestamp>.<body>">` |

**Order and retries.** The next event comes only once your endpoint answers `2xx`. Anything
else, including a timeout (10 s) or a redirect, retries the same event after 1, 2, 4 …
seconds, at most every ten minutes. The delivery position lives in the database and survives
restarts; when several instances run, only one delivers. Answer `2xx` quickly and do the work
afterwards, and discard a `webhook-id` you have already seen.

**Verify.** Take the Base64 bytes after `whsec_` as the key, compute HMAC-SHA256 over
`webhook-id + "." + webhook-timestamp + "." + raw body`, encode the result as Base64 and
compare it in constant time with each `v1,` entry. Reject timestamps more than five minutes
off. Every Standard Webhooks library does exactly that; in Rust:

```rust
let key = nameplate_service::webhook::Key::parse("whsec_…")?;
let id = nameplate_service::webhook::verify_headers(&key, &headers, &body, now_unix_secs)?;
let event = nameplate_events::envelope::open(&body)?;
```

**Endpoint rules.** `https`, except for `localhost`, `127.x` and `::1`; no credentials in the
URL. If only one of the two variables is set, or one is invalid, `nameplated serve` does not
start and says why.

**Observe.** `/readyz` shows under `info.webhook` how far delivery has got: endpoint (origin
only), last delivered, how many are waiting, the backlog in seconds and the last error. A
backlog does not make the register unready.
