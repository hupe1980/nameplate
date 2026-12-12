+++
title = "API"
slug = "api"
description = "Die REST-API des Registers: Geräte abfragen, Befunde, Plätze, Horizont und Suche lesen, Fakten schreiben, Pläne rechnen. OpenAPI 3.1, JSON, RFC 9457."
weight = 70

[extra]
group = "Anbinden"
+++

Alles, was der [Schreibtisch](@/docs/desk.de.md) zeigt, kommt über diese API, und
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

  Betrifft ein Fehler ein Feld der Anfrage, nennt `field` es, etwa `capacity` oder `scope`.

- **Anmeldung mit Bearer-Token**, wenn eingerichtet: `nameplate:read` zum Lesen,
  `nameplate:write` zum Schreiben ([Anmeldung](@/docs/sign-in.de.md)). Ohne sie nur Loopback.

## Lesen

| Anfrage | Antwort |
|---|---|
| `GET /api/v1/devices/{key}` | ein Gerät mit Typenschild, Platz, Frist, Herleitung und Lebenslauf. `key` ist die UUID, die Gerätenummer, die DIN-Nummer oder eine externe Kennung |
| `GET /api/v1/places/{key}` | was an einer MeLo oder einem Standort eingebaut ist, wer vorher da war, sein Gebäude und dessen andere Plätze |
| `GET /api/v1/devices?q=` | die Geräte zu einer [Abfrage](@/docs/queries.de.md), nach Fälligkeit; blättern mit `cursor` und `limit` (höchstens 500) |
| `GET /api/v1/findings` | die [Befunde](@/docs/findings.de.md) zum Stichtag: alle vierzehn Prüfungen, die dringendste zuerst |
| `GET /api/v1/horizon` | je Bauart: überfällig, ohne Frist, fällig in diesem und den acht folgenden Jahren; in `totals.planned` die davon geplanten |
| `GET /api/v1/plans`, `GET /api/v1/plans/{id}` | die [Pläne](@/docs/plans.de.md), einer mit Wellen und Fortschritt |
| `GET /api/v1/plans/{id}/work`, `GET /api/v1/work/{reference}` | die [Aufträge](@/docs/work-requests.de.md#in-der-api) eines Plans, einer mit Zeilen und Rückmeldungen |
| `GET /api/v1/gateways?filter=` | die [Gateways](@/docs/gateways.de.md), wie imsys sie zuletzt meldete, mit dem Register daneben; `filter` ist `all`, `unknown`, `certificate`, `silent` oder `foreign` |
| `GET /api/v1/lots`, `GET /api/v1/lots/{id}` | die [Lose](@/docs/lots.de.md) mit spätestem sicheren Prüfbeginn; `land` und `capacity` sind Pflicht. `…/losakte.csv` die Losakte |
| `GET /api/v1/search?q=` | eine Kennung, genau, nicht unscharf: Gerät vor Platz |
| `GET /api/v1/events` | die [Ereignisse](@/docs/events.de.md) als Feed, mit `cursor` und `limit` |

```console
$ curl -s 'localhost:8080/api/v1/devices?q=befund:vorzeitig&limit=2' | jq -c '.items[]'
{"device":"01635f14-0a78-73e3-993e-b5fadd77b7a7","number":"E-0009017","flag":"XMB","bauart":"Beispielzähler eHZ-B","row":"6.3","due":"2025-01-04","status":"ended-early","place":"DE9999901234500000000000000007729","role":"meter","findings":["ended-early-installed"]}
{"device":"015678de-8c10-7b26-a20c-e509714002f1","number":"E-0045371","flag":"XMA","bauart":"Musterzähler E3","row":"6.3","due":"2025-01-15","status":"ended-early","place":"DE9999901234500000000000000039008","role":"meter","findings":["ended-early-installed"]}
```

Die Antwort nennt die Abfrage in `query` so, wie nameplate sie gelesen hat, ihre Bedingungen
in `terms` und auf der ersten Seite die Gesamtzahl in `total`. Eine Seite endet mit
`next_cursor`, solange es weitergeht; gib ihn mit derselben Abfrage als `cursor` zurück. Der
Cursor ist ein Schlüssel (Fälligkeit und Gerät), keine Seitenzahl: was währenddessen dazukommt,
verschiebt keine Zeile auf eine andere Seite. Eine Abfrage, die nameplate nicht lesen kann, ist
ein `400 query-invalid` mit `position` und `hint`. Jede Abfrage läuft lesend und höchstens zehn
Sekunden; was länger braucht, bricht nameplate ab und antwortet `503 query-too-slow`. Noch
einmal fragen hilft dann nicht, eine engere Abfrage schon.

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
`findings` nennt die [Befunde](@/docs/findings.de.md) des Geräts. `reason` sagt, warum es keine Frist gibt (die Bauart setzt keine, etwa ein Smart-Meter-Gateway,
oder kein Fristbeginn ist bekannt); dann ist `due` `null`.
`steps` enthält die [Herleitung](@/docs/derivation.de.md): je Schritt `text`, `rule`, `quote`
(der Wortlaut), `result` und `inference`. `cache_matches` sagt, ob die gespeicherte Frist mit
einer frischen Herleitung übereinstimmt. `history` ist der Lebenslauf, mit Korrekturen.

## Schreiben

```http
POST /api/v1/facts
Content-Type: application/json
```

Der Körper ist ein [Fakt](@/docs/register.de.md#fakten) `nameplate.fact/1` oder eine Liste von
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
| `401`, `403` | mit Anmeldung: kein gültiges Token oder nur `nameplate:read` |
| `403` `host-refused` | ohne Anmeldung: der `Host`-Kopf ist nicht `localhost`, `127.x` oder `::1` |
| `413` `request-too-large` | über 16 MiB |
| `415` `media-type-unsupported` | nicht `application/json` |

```json
{ "status": 422, "code": "device-known", "detail": "Ein Gerät XMA mit der Seriennummer 10005308 ist schon erfasst.",
  "index": 1, "field": "serial" }
```

`application/json` und die Prüfung des `Host`-Kopfs sind ohne Anmeldung zusammen der Schutz
gegen Cross-Site-Anfragen und DNS-Rebinding: eine fremde Webseite kann keinen Fakt einschleusen.
Mit Anmeldung schützt das Token.

**Sicher zu wiederholen.** Derselbe Fakt unter derselben `id` noch einmal ist kein Fehler:
wer nach einem Abbruch nicht weiß, ob sein Stapel ankam, schickt ihn einfach erneut. Ein
anderer Fakt unter einer schon vergebenen `id` wird abgelehnt (`fact-known`).

Einen ganzen ERP-Export übernimmst du nicht als Fakten, sondern als Datei: `POST
/api/v1/imports/preview` zeigt, was sich ändern würde, `POST /api/v1/imports` übernimmt es.
Beide nehmen die Datei als `text/csv`, `GET /api/v1/profiles` nennt die Profile; die Regeln stehen beim [Abgleich](@/docs/erp-import.de.md#uber-http).

Einen [Plan](@/docs/plans.de.md#in-der-api) rechnest du mit `POST /api/v1/plans/preview`, legst
ihn mit `POST /api/v1/plans` als Entwurf an, änderst ihn mit `PUT /api/v1/plans/{id}` oder
löschst ihn mit `DELETE`, schreibst ihn mit `POST /api/v1/plans/{id}/commit` fest und ziehst
ihn mit `POST …/withdraw` zurück. Den Bescheid zu einem [Los](@/docs/lots.de.md#bescheid) erfasst
`POST /api/v1/lots/{id}/bescheid`, für alle Mitglieder in einem Zug. Hinweise an einem
[Auftrag](@/docs/work-requests.de.md#in-der-api) erledigt `POST …/lines/{line}/settle`; `POST
…/lines/{line}/retry` wendet eine Zeile erneut an, wenn ein Mensch nachgetragen hat, was fehlte. Für alle
gelten dieselben Regeln für Anmeldung, `Host` und JSON.

Jeder neu erfasste Fakt wird ein [Ereignis](@/docs/events.de.md) `de.nameplate.fact.recorded`;
bewegt er eine Frist, kommt `de.nameplate.frist.changed` dazu. Beide liest du im Feed
`GET /api/v1/events` oder bekommst sie als Webhook.

## KI-Vorschläge

Mit einem eingerichteten [Modell](@/docs/ai.de.md) schlägt das Register vor, was ein Mensch dann
übernimmt. Jeder Vorschlag ist schon von nameplate beurteilt und trägt
`generated: {model, disclosure}`; keiner schreibt etwas. Es gelten dieselben Regeln für `Host`
und Medientyp wie beim Schreiben.

| Anfrage | Körper | Antwort |
|---|---|---|
| `GET /api/v1/proposals` | – | `{model, processor, kinds}`: was mit diesem Modell geht |
| `POST /api/v1/proposals/query` | `{"question": "…"}`, höchstens 500 Zeichen | die Abfrage, ihre Bedingungen |
| `POST /api/v1/proposals/profile?profile=P` | der Export als `text/csv` | das Profil als TOML, Urteil `better`, `same`, `worse` oder `invalid`, Zeilen vorher und nachher |
| `POST /api/v1/proposals/bauart` | `{"bauart": "…"}` | eine Zeile der Anlage 7, eine Ausnahme oder eine Rückfrage, Urteil `fits`, `contradicts` oder `unknown` |
| `POST /api/v1/proposals/plate?device=G` | das Foto als `image/jpeg`, `image/png` oder `image/webp`, höchstens 8 MiB | jedes Feld `equal`, `differs`, `unread` oder `inconsistent`, das Fristende mit beiden Kennzeichnungen |
| `POST /api/v1/proposals/bauart/confirm` | `{"bauart", "row", "by"}` | `201`: die Korrektur des Bauart-Fakts |
| `POST /api/v1/proposals/plate/confirm` | `{"device", "marking" oder "serial", "by"}` | `201`: die Korrektur des Geräte-Fakts |

Eine bestätigte Korrektur nennt als Quelle `ai:<art>:<modell>:<kürzel>` und gilt ab dem Tag
des korrigierten Fakts.

| Antwort | Wann |
|---|---|
| `501` `model-unconfigured` | kein `NAMEPLATE_MODEL`: nameplate arbeitet ohne |
| `403` `processor-required` | ein Foto, aber das Modell ist nicht als Auftragsverarbeiter erklärt |
| `422` `question-unanswered` | auch der zweite Versuch ergab keine lesbare Abfrage |
| `502` `model-answer-invalid`, `model-refused` | die Antwort hatte nicht die verlangte Form, oder der Anbieter lehnte ab |
| `503` `model-busy` | schon vier Vorschläge in Arbeit |
| `504` `model-timeout` | keine Antwort in 60 Sekunden |
