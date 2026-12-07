+++
title = "API"
description = "Die REST-API des Registers: Geräte, Plätze, Fälligkeit, Horizont und Suche lesen, Fakten schreiben. OpenAPI 3.1, JSON, RFC 9457."
weight = 70

[extra]
group = "Anbinden"
+++

Alles, was der [Schreibtisch](@/docs/schreibtisch.md) zeigt, kommt über diese API, und
nichts darüber hinaus: was der Schreibtisch kann, kann dein System auch. Die Beschreibung als
OpenAPI 3.1 liegt unter `/api/v1/openapi.json` und im Repository unter
`services/nameplated/openapi.json`; Clients lassen sich daraus erzeugen.

## Grundregeln

- **Zwei Zeitachsen.** Jede lesende Anfrage nimmt `on` (der Stichtag, `JJJJ-MM-TT`, Vorgabe
  heute in Berlin) und, wo es Sinn hat, `known_at` (der Kenntnisstand, RFC 3339 oder ein Tag,
  der dann 23:59:59 Berlin bedeutet). Jede Antwort sagt unter `as_of`, wofür sie gilt.
- **Codes englisch, Sätze deutsch.** Feldnamen und Codes sind stabil und englisch; Texte für
  Menschen (`summary`, `detail`, Schritte der Herleitung) sind deutsch.
- **Fehler nach RFC 9457.** `application/problem+json` mit `status`, einem stabilen `code` und
  einem deutschen `detail`:

  ```json
  { "status": 404, "code": "device-unknown",
    "detail": "Zu diesem Schlüssel ist kein Gerät erfasst." }
  ```

- **Keine Anmeldung, nur Loopback.** Siehe [Betrieb](@/docs/betrieb.md#was-du-davorstellen-musst).

## Lesen

| Anfrage | Antwort |
|---|---|
| `GET /api/v1/devices/{key}` | ein Gerät mit Typenschild, Platz, Frist, Herleitung und Lebenslauf. `key` ist die UUID, die Gerätenummer, die DIN-Nummer oder eine externe Kennung |
| `GET /api/v1/places/{key}` | was an einer MeLo oder einem Standort eingebaut ist, und wer vorher da war |
| `GET /api/v1/due` | die Fälligkeitsliste: `year`, `overdue`, `bauart`, `stock`; blättern mit `cursor` und `limit` |
| `GET /api/v1/horizon` | je Bauart: überfällig, ohne Frist, fällig in diesem und den acht folgenden Jahren |
| `GET /api/v1/search?q=` | eine Kennung, genau, nicht unscharf: Gerät vor Platz |
| `GET /api/v1/events` | die [Ereignisse](@/docs/ereignisse.md) als Feed, mit `cursor` und `limit` |

```console
$ curl -s 'localhost:8080/api/v1/due?overdue=true&limit=2' | jq -c '.items[]'
{"device":"01853f2c-3948-758d-849c-949e3fd7b1a5","number":"E-0028852","bauart":"Beispielzähler eHZ-B","due":"2025-01-11","status":"ended-early","place":"DE9999901234500000000000000024722","role":"meter"}
{"device":"01785ede-e810-7d31-990e-1f764ece5572","number":"W-0016353","bauart":"Musterwasser Q3 2,5","due":"2025-01-15","status":"ended-early","place":"WS-0013976","role":"meter"}
```

Eine Seite der Fälligkeitsliste endet mit `next_cursor` (hier `"2025-01-15_01785ede-…"`), solange
es weitergeht; gib ihn als `cursor` zurück. Der Cursor ist ein Schlüssel (Fälligkeit und Gerät), keine Seitenzahl:
was währenddessen dazukommt, verschiebt keine Zeile auf eine andere Seite.

### Ein Gerät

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

`ended_early_on` ist der Tag, an dem eine Frist vorzeitig endete (MessEG § 37 Abs. 2).
`reason` sagt, warum es keine Frist gibt (die Bauart setzt keine, etwa ein Smart-Meter-Gateway,
oder kein Fristbeginn ist bekannt); dann ist `due` `null`.
`steps` enthält die [Herleitung](@/docs/herleitung.md): je Schritt `text`, `rule`, `quote`
(der Wortlaut), `result` und `inference`. `cache_matches` sagt, ob die gespeicherte Frist mit
einer frischen Herleitung übereinstimmt. `history` ist der Lebenslauf, mit Korrekturen.

## Schreiben

```http
POST /api/v1/facts
Content-Type: application/json
```

Der Körper ist ein [Fakt](@/docs/register.md#fakten) `nameplate.fact/1` oder eine Liste von
höchstens 10.000 (16 MiB). Entweder werden alle erfasst oder keiner; eine Ablehnung nennt den
Index des ersten abgelehnten Fakts und sein Feld.

```console
$ curl -s localhost:8080/api/v1/facts -H 'content-type: application/json' --data-binary @fakten.json
{"recorded":1204,"already_recorded":0}
```

| Antwort | Wann |
|---|---|
| `201` `{"recorded", "already_recorded"}` | mindestens ein Fakt war neu |
| `200` dieselbe Form | nichts war neu: ein wiederholter Stapel |
| `422` mit `index` und `field` | ein Fakt wurde abgelehnt, z. B. `device-known`, `recorded-backwards`; nichts wurde erfasst |
| `400` `body-malformed` | kein UTF-8 oder kein JSON |
| `403` `host-refused` | der `Host`-Kopf ist nicht `localhost`, `127.x` oder `::1` |
| `413` `request-too-large` | über 16 MiB |
| `415` `media-type-unsupported` | nicht `application/json` |

```json
{ "status": 422, "code": "device-known", "detail": "Ein Gerät XMA mit der Seriennummer 10005308 ist schon erfasst.",
  "index": 1, "field": "serial" }
```

`application/json` und die Prüfung des `Host`-Kopfs sind zusammen der Schutz gegen
Cross-Site-Anfragen und DNS-Rebinding, solange das Register keine Anmeldung hat: eine fremde
Webseite kann keinen Fakt einschleusen.

**Sicher zu wiederholen.** Derselbe Fakt unter derselben `id` noch einmal ist kein Fehler:
wer nach einem Abbruch nicht weiß, ob sein Stapel ankam, schickt ihn einfach erneut. Ein
anderer Fakt unter einer schon vergebenen `id` wird abgelehnt (`fact-known`).

Jeder neu erfasste Fakt wird ein [Ereignis](@/docs/ereignisse.md) `de.nameplate.fact.recorded`;
bewegt er eine Frist, kommt `de.nameplate.frist.changed` dazu. Beide liest du im Feed
`GET /api/v1/events` oder bekommst sie als Webhook.
