+++
title = "Aufträge"
slug = "auftraege"
description = "Aus einem festgeschriebenen Plan werden Aufträge für den Außendienst; die signierten Rückmeldungen werden zu Ausbau, Zugang und Einbau im Register."
weight = 48

[extra]
group = "Verstehen"
+++

Ein festgeschriebener [Plan](@/docs/plans.de.md) sagt, welcher Besuch in welchen Monat gehört.
Aus jedem Besuch macht nameplate beim Festschreiben einen **Auftrag** für den Außendienst im
offenen Vertrag `work-request@1` (TMF697). Der Außendienst meldet zurück, was er getan hat;
nameplate erfasst daraus Ausbau, Zugang und Einbau als [Fakten](@/docs/register.de.md). Was es
nicht sicher erfassen kann, legt es einem Menschen vor.

## Was ein Auftrag enthält

| Feld | Inhalt |
|---|---|
| `client_reference` | `nameplate:plan/P-3/0042`, bei mehr als 20 Geräten je Besuch `…/0042-2` |
| `site` | der Gebäudeschlüssel, wenn gebündelt, sonst der Platz; die MeLo, wenn der Platz eine ist |
| `cause` | `eichfrist` (Turnuswechsel), `rollout` (iMSys), `remote-readability`, `maintenance`; dazu `P-3` |
| `earliest_date` | der erste Tag des Besuchsmonats; bei iMSys frühestens drei Monate nach der Ankündigung (MsbG § 37 Abs. 2) |
| `due_date` | die früheste Frist der Geräte, sonst der letzte Tag des Monats |
| `lines` | je Gerät eine Zeile, höchstens 20: Tausch oder Prüfung, Sparte, Nummer, Seriennummer, DIN-Nummer, Hersteller, Kennzeichnungsjahr, und was eingebaut werden soll |

Eine Anschrift enthält der Auftrag nicht: das Register führt keine. Der Auftrag wird mit dem
Plan festgeschrieben und ändert sich danach nicht mehr. Geräte, deren Bauart keine Zeile der
Anlage 7 hat, bekommen keinen Auftrag; der Plan zählt sie aus.

## Schattenbetrieb

Ohne `NAMEPLATE_WORK_URL` sendet nameplate nichts. Die Aufträge sind gebaut und auf dem
Desk zu sehen, und `nameplated work export P-3` schreibt sie als JSON Lines. So
prüfst du sie, bevor ein Außendienst sie bekommt.

## Senden

Mit `NAMEPLATE_WORK_URL` schickt ein Arbeiter jeden bereiten Auftrag per `POST`, einen nach
dem anderen:

- mit `Idempotency-Key` = `client_reference`: ein wiederholter Auftrag legt keinen zweiten an;
- mit einem Token aus dem Client-Credentials-Grant deines Identity-Providers;
- nur über `https://`, ohne Weiterleitungen; `http://` nur an diese Maschine oder an einen
  Host aus `NAMEPLATE_ALLOW_HOSTS`, etwa im eigenen Compose-Netz;
- nie zweimal zugleich, auch wenn mehrere `nameplated` an derselben Datenbank laufen.

| Antwort | Folge |
|---|---|
| `2xx` | `gesendet`; eine mitgeschickte `id` wird zur Arbeitsauftragsnummer |
| `400`, `422` | `abgelehnt`, mit dem `detail` des Empfängers als Begründung; `422` heißt: unter dieser Referenz liegt schon ein anderer Auftrag |
| `409` | der Empfänger bearbeitet die erste Sendung noch: später noch einmal, dann kommt ihre Antwort |
| `401` | einmal ein neues Token, dann wie jeder andere Fehler |
| alles andere | später noch einmal, nach 1 s, 2 s, 4 s … höchstens 10 min |

Die Antworten folgen REF-4 des Stacks. Bei `409`, `429` und `503` legt ein `Retry-After` in
Sekunden den frühesten nächsten Versuch fest, höchstens eine Stunde. Bis ein Auftrag gesendet
ist, stehen die letzten Worte des Empfängers an ihm.

Ziehst du den Plan zurück, werden seine ungesendeten Aufträge `zurückgezogen`. Gesendete
markiert nameplate mit „beim Außendienst von Hand stornieren": der Vertrag kennt noch keine
Stornierung.

## Rückmeldungen

Der Außendienst meldet jeden Stand als CloudEvent mit `dataschema`
`urn:open-utility-stack:work-request:1`, signiert nach Standard Webhooks, an
`POST /hooks/work-request`. Diese Adresse hat einen eigenen Listener (`NAMEPLATE_HOOKS_BIND`),
der nichts anderes kann und deshalb im Netz stehen darf: jede Zustellung prüft er zuerst an
ihrer Signatur.

- Eine Zustellung zählt einmal. Dieselbe Ereignis-Id noch einmal ändert nichts.
- Ein Auftrag geht nie aus `erledigt`, `teilweise`, `gescheitert` oder `storniert` zurück; eine
  ältere Meldung überschreibt keine neuere.
- Ablesewerte nimmt nameplate nicht an und speichert sie nicht.

Für eine erledigte Zeile erfasst nameplate unter der Quelle `work:<client_reference>`:

1. **Ausbau** des beauftragten Geräts, wenn das gemeldete Typenschild passt (Seriennummer oder
   DIN-Nummer, Hersteller),
2. **Zugang** des neuen Geräts: die Bauart über die Zulassung, sonst über Hersteller und Typ;
   die Nummer aus der Meldung, sonst `<FLAG>-<Seriennummer>`,
3. **Einbau** am Platz der Zeile, in der Rolle des alten Geräts, am gemeldeten Tag.

Das neue Gerät hat seine Eichfrist aus dem Kennzeichnungsjahr, das alte ist ausgebaut und
fällt aus den Befunden. Jeder Fakt geht als [Ereignis](@/docs/events.de.md) hinaus.
Dieselbe Meldung zweimal erfasst nichts doppelt.

## Was ein Mensch prüft

Was nameplate nicht sicher erfassen kann, wird zum **Hinweis** an der Zeile und zum
[Befund](@/docs/findings.de.md) `auftrag`:

| Hinweis | Was passiert ist |
|---|---|
| `plate-differs` | das ausgebaute Gerät ist nicht das beauftragte: kein Ausbau erfasst |
| `bauart-unknown` | die Bauart des neuen Geräts ist nicht im Register: kein Zugang erfasst |
| `number-assumed` | die Meldung hatte keine Gerätenummer: `<FLAG>-<Seriennummer>` angenommen |
| `marking-differs` | das gemeldete Kennzeichnungsjahr weicht vom Register ab |
| `metrology-concern` | der Außendienst meldet einen Zweifel an der Messrichtigkeit |
| `not-recorded` | das Register lehnt ab, etwa weil der Platz schon besetzt ist |

Ein Zweifel an der Messrichtigkeit beendet keine Frist von selbst: das entscheidet ein Mensch
(MessEG § 37 Abs. 2). Hast du nachgetragen, was fehlte, etwa die Bauart, übernimmt
„Erneut übernehmen" die Zeile noch einmal aus der Rückmeldung. „Hinweise erledigt" schließt
sie mit deinem Kürzel.

## Mit fieldlink

[fieldlink](https://hupe1980.github.io/fieldlink/) nimmt die Aufträge an und meldet zurück.
`just demo` startet beide nebeneinander mit einem Identity-Provider, `just rehearsal` spielt
einen Plan durch: zwei Zähler, ein Auftrag zweimal gesendet, ein Tausch vor Ort, eine
Stornierung, und prüft am Ende, dass jeder Auftrag einmal ankam, jede Zeile abgeschlossen ist
und der neue Zähler mit seiner Frist im Register steht ([Betrieb](@/docs/operations.de.md#demo)).

Was du dabei wissen solltest:

- fieldlink braucht die Anschriften der Standorte in seiner `sites.csv`; nameplate führt keine.
  `nameplated seed --sites` schreibt erfundene für Musterstadt.
- fieldlink nimmt Tausch und Prüfung an, aus seinem Katalog nur Strom. Ein wiederholter Auftrag
  bekommt die erste Antwort noch einmal (`Idempotent-Replayed`).
- `erledigt` kommt mit der Abnahme, bis zu zwei Wochen nach dem Besuch.
- Aufträge eines Plans und Monats werden dort ein Paket für eine Firma.

## Auf dem Desk

Ein festgeschriebener Plan zeigt seine Aufträge: Zahlen je Zustand zum Filtern, je Auftrag
Zeitfenster, Ort, Zustand und erledigte Zeilen. Ein Auftrag öffnet sich seitlich mit seinen
Zeilen, den Hinweisen, den Rückmeldungen und dem Auftrag als JSON zum Kopieren. Im
Schattenbetrieb steht das oben, unübersehbar.

{{ <shot name="plan-work" alt="Die zwei Aufträge eines Plans nach dem Außendienst: einer erledigt mit offener Rückmeldung, einer storniert" /> }}

## Auf der Kommandozeile

| Befehl | |
|---|---|
| `nameplated work show P-3 [--state ready,sent]` | die Aufträge eines Plans |
| `nameplated work show nameplate:plan/P-3/0042` | ein Auftrag mit Zeilen und Hinweisen |
| `nameplated work export P-3` | die Aufträge als JSON Lines auf stdout |
| `nameplated work receive < ereignis.json` | eine Rückmeldung übernehmen, als wäre sie zugestellt worden |

## In der API

| | |
|---|---|
| `GET /api/v1/plans/{id}/work?state=&after=` | die Aufträge eines Plans, Zahlen je Zustand, höchstens 100 je Seite |
| `GET /api/v1/work/{reference}` | ein Auftrag mit Dokument, Zeilen und Rückmeldungen |
| `POST /api/v1/work/{reference}/lines/{line}/settle` | Hinweise erledigt, `{"by": "hu"}` |
| `POST /api/v1/work/{reference}/lines/{line}/retry` | die Zeile erneut übernehmen, `{}` |

Für KI-Assistenten gibt es `plan_work` und `work_request`, nur lesend ([MCP](@/docs/mcp.de.md)).

## Einstellungen

| Variable | Bedeutung |
|---|---|
| `NAMEPLATE_WORK_URL` | der Empfänger der Aufträge; ohne: Schattenbetrieb |
| `NAMEPLATE_ALLOW_HOSTS` | Hosts, die auch über `http://` erreicht werden dürfen, durch Komma getrennt |
| `NAMEPLATE_WORK_TOKEN_URL` | der Token-Endpunkt deines Identity-Providers |
| `NAMEPLATE_WORK_CLIENT_ID` | der Client |
| `NAMEPLATE_WORK_CLIENT_SECRET` / `_FILE` | sein Geheimnis |
| `NAMEPLATE_WORK_SCOPE` | der Scope, wenn einer verlangt wird |
| `NAMEPLATE_HOOKS_BIND` | die Adresse für Rückmeldungen, etwa `0.0.0.0:8280` |
| `NAMEPLATE_WORK_HOOK_SECRET` / `_FILE` | der Schlüssel `whsec_…`, mit dem der Außendienst signiert |

`/readyz` zeigt unter `info.work`, ob nameplate sendet und wie viele Aufträge warten.
