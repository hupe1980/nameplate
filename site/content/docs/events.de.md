+++
title = "Ereignisse und Webhooks"
slug = "ereignisse"
description = "Was im Register geschieht, als CloudEvents: abholbar als Feed oder zugestellt als signierte Standard Webhooks, in Reihenfolge und ohne Verlust."
weight = 80

[extra]
group = "Anbinden"
+++

Dein ERP soll erfahren, wenn sich die Frist eines Zählers ändert, ohne jede Nacht den ganzen
Bestand abzufragen. Dafür schreibt das Register zu jedem Fakt ein Ereignis, in derselben
Transaktion wie den Fakt: kein Fakt ohne Ereignis, kein Ereignis ohne Fakt. Du holst sie ab
(**Feed**) oder lässt sie dir schicken (**Webhook**), je nachdem, was dein System besser kann.

## Die Ereignisse

Jedes Ereignis ist ein [CloudEvent 1.0](https://cloudevents.io) im strukturierten
JSON-Format. `source` ist `urn:nameplate:register`, `id` eine UUIDv7, `subject` das
betroffene Gerät (`device/<uuid>`) oder die Bauart (`bauart/<uuid>`).

| `type` | Wann | `data` |
|---|---|---|
| `de.nameplate.fact.recorded` | ein Fakt wurde erfasst, Korrekturen eingeschlossen | der Fakt selbst, als [`nameplate.fact/1`](@/docs/register.de.md#fakten) |
| `de.nameplate.frist.changed` | die Frist eines Geräts hat sich bewegt: Fälligkeit, letzter Tag oder Zustand | vorher, nachher, Regelstand und Ursache |

Ein Fakt, der keine Frist bewegt (ein Einbau, ein Ausbau), bringt nur `fact.recorded`. Ein
Stapel, der ein zweites Mal kommt, bringt keines: es wurde nichts Neues erfasst. Eine neue
Regel, angewandt mit `nameplated rederive --apply`, bringt ein `frist.changed` für jedes
Gerät, dessen Frist sie verschiebt, mit `"cause": {"kind": "rederive"}`.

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

`before` ist `null`, wenn das Gerät gerade erst erfasst wurde; `after` ist `null`, wenn sein
Eingang zurückgezogen wurde. `on` ist der Tag in Berlin, an dem beide Zustände gelten. Die
JSON-Schemas liegen unter
[`/schemas/events/v1/`](https://hupe1980.github.io/nameplate/schemas/events/v1/de.nameplate.frist.changed.json).

## Abholen: der Feed

```console
$ curl -s 'localhost:8080/api/v1/events?limit=100'
{ "items": [ { "specversion": "1.0", … }, … ], "next_cursor": "42" }
$ curl -s 'localhost:8080/api/v1/events?cursor=42'
```

Die Ereignisse kommen in der Reihenfolge, in der sie erfasst wurden, und ändern sich nie.
Merke dir `next_cursor`, nachdem du eine Seite verarbeitet hast, und frag beim nächsten Mal
damit: so liest du jedes Ereignis genau einmal. Auf der letzten Seite ist `next_cursor` der
Stand, mit dem du wieder fragst. `limit` liegt zwischen 1 und 500, Vorgabe 100.

## Zugestellt: Webhooks

```sh
export NAMEPLATE_WEBHOOK_URL=https://erp.example/hooks/nameplate
export NAMEPLATE_WEBHOOK_SECRET="whsec_$(openssl rand -base64 32)"   # oder …_SECRET_FILE
nameplated serve
```

Dein Empfänger braucht denselben Wert. `nameplated serve` schickt jedes Ereignis einzeln als `POST` mit
`Content-Type: application/cloudevents+json`, nach
[Standard Webhooks](https://www.standardwebhooks.com) signiert:

| Kopf | Inhalt |
|---|---|
| `webhook-id` | die `id` des CloudEvents; daran erkennst du eine Wiederholung |
| `webhook-timestamp` | Unix-Sekunden |
| `webhook-signature` | `v1,<Base64 von HMAC-SHA256 über "<id>.<timestamp>.<body>">` |

**Reihenfolge und Wiederholung.** Erst wenn dein Endpunkt mit `2xx` antwortet, kommt das
nächste Ereignis. Alles andere, auch eine Zeitüberschreitung (10 s) oder eine Umleitung,
wiederholt dasselbe Ereignis nach 1, 2, 4 … Sekunden, höchstens alle zehn Minuten. Der Stand
liegt in der Datenbank und übersteht Neustarts; laufen mehrere Instanzen, liefert nur eine.
Antworte schnell mit `2xx` und arbeite danach, und verwirf eine `webhook-id`, die du schon
kennst.

**Prüfen.** Nimm die Base64-Bytes nach `whsec_` als Schlüssel, rechne HMAC-SHA256 über
`webhook-id + "." + webhook-timestamp + "." + Rohkörper`, kodiere das Ergebnis Base64 und
vergleiche es in konstanter Zeit mit jedem `v1,`-Eintrag. Lehne Zeitstempel ab, die mehr als
fünf Minuten abweichen. Jede Standard-Webhooks-Bibliothek tut genau das; in Rust:

```rust
let key = nameplate_service::webhook::Key::parse("whsec_…")?;
let id = nameplate_service::webhook::verify_headers(&key, &headers, &body, now_unix_secs)?;
let event = nameplate_events::envelope::open(&body)?;
```

**Regeln für den Endpunkt.** `https`, außer für `localhost`, `127.x` und `::1`; keine
Zugangsdaten in der URL. Ist nur eine der beiden Variablen gesetzt oder eine ungültig, startet
`nameplated serve` nicht und sagt warum.

**Beobachten.** `/readyz` zeigt unter `info.webhook`, wie weit die Zustellung ist: Endpunkt
(nur der Ursprung), zuletzt zugestellt, wie viele warten, der Rückstand in Sekunden und der
letzte Fehler. Ein Rückstand macht das Register nicht unbereit.
