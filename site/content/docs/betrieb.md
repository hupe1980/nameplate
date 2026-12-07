+++
title = "Betrieb"
description = "nameplated betreiben: Einstellungen, Rollen in PostgreSQL, Proben, Logs, Herunterfahren und was du vor das Register stellen musst."
weight = 110

[extra]
group = "Betreiben"
+++

`nameplated` ist ein einzelnes Programm ohne Zustand außerhalb von PostgreSQL. Du kannst es
neu starten, ersetzen oder mehrfach betreiben; alles Wissen liegt in der Datenbank.

## Einstellungen

Jede Einstellung kommt aus der Umgebung, mit dem Präfix `NAMEPLATE_`. Geheimnisse können
stattdessen aus einer Datei kommen (`…_FILE`, etwa für Docker- oder Kubernetes-Secrets);
beides zugleich ist ein Fehler, damit nie unklar ist, welcher Wert gilt. Geheimnisse
erscheinen in keinem Log.

| Variable | Bedeutung | Vorgabe |
|---|---|---|
| `NAMEPLATE_DATABASE_URL` / `_FILE` | Verbindung als Laufzeitrolle | – |
| `NAMEPLATE_OWNER_URL` / `_FILE` | Verbindung als Eigentümer, nur für `nameplated schema` | – |
| `NAMEPLATE_HTTP_BIND` | Adresse für Schreibtisch, API und MCP | `127.0.0.1:8080` |
| `NAMEPLATE_OPS_BIND` | Adresse für die Proben | Port der HTTP-Adresse + 100 |
| `NAMEPLATE_DESK_DIR` | der gebaute Schreibtisch | `desk/dist` |
| `NAMEPLATE_LOG` | Filter im `tracing`-Format, z. B. `info,nameplated=debug` | `info` |
| `NAMEPLATE_LOG_FORMAT` | `json` oder `text` | `json`, außer im Terminal |
| `NAMEPLATE_WEBHOOK_URL` | Empfänger der [Ereignisse](@/docs/ereignisse.md#zugestellt-webhooks) | aus |
| `NAMEPLATE_WEBHOOK_SECRET` / `_FILE` | Schlüssel `whsec_…` zum Signieren | – |

## PostgreSQL

nameplate braucht PostgreSQL 18 und zwei Rollen:

- **`nameplate_owner`** besitzt Schema und Tabellen. Nur `nameplated schema` verbindet sich
  so, einmal, bei einer leeren Datenbank.
- **`nameplate_app`** ist die Rolle im Betrieb. Sie darf lesen und Fakten anhängen, aber keinen
  Fakt ändern oder löschen und kein Schema anfassen. Das Register ist auch dann nur
  anhängend, wenn jemand im Code einen Fehler macht. Statistiken pflegen darf sie
  (`MAINTAIN`), damit der Planer nach `nameplated seed` nicht raten muss.

`deploy/postgres/init.sql` legt die Laufzeitrolle an; `compose.yaml` zeigt ein vollständiges
Setup für die Entwicklung. Ausschlussbedingungen in der Datenbank stellen sicher, dass nie zwei
Geräte zugleich denselben Platz in derselben Rolle besetzen, auch bei gleichzeitigen Schreibern.

## Proben

Die Proben antworten auf einer eigenen Adresse, nie auf der öffentlichen: ein Browser
erreicht keine Probe, eine Probe keinen Schreibtisch.

| Pfad | Antwort |
|---|---|
| `GET /livez` | `200 {"name": "nameplated", "version": "0.0.1"}`, solange der Prozess lebt |
| `GET /readyz` | `200 {"ready": true, "probes": {"postgres": {"state": "up"}}, "info": {…}}`, sonst `503` mit dem, worauf es wartet; `info.webhook` zeigt den Stand der Zustellung |

Die Datenbank wird alle fünf Sekunden geprüft. Fällt sie aus, wird `/readyz` `503`, und
die API antwortet mit `503 store-unavailable` statt zu hängen.

## Herunterfahren

Auf `SIGTERM` oder `Strg+C` nimmt `nameplated` keine neuen Verbindungen mehr an, lässt laufende
Anfragen bis zu zwei Sekunden ausreden und beendet sich.

## Logs

Ein Ereignis je Zeile, als JSON, mit Zeitpunkt, Stufe, Ziel und Feldern; im Terminal lesbar
als Text. Der Inhalt von Fakten steht nie im Log.

## Was du davorstellen musst

`nameplated` hat noch keine Anmeldung. Deshalb bindet es nur an Loopback-Adressen und
verweigert den Start an jeder anderen (`NotLoopback`). Wer das Register im Netz anbieten will,
stellt einen Reverse Proxy davor, der Anmeldung und TLS übernimmt, etwa
[oauth2-proxy](https://oauth2-proxy.github.io/oauth2-proxy/) hinter Caddy oder nginx.

Jede Antwort trägt eine strikte Content Security Policy, `X-Content-Type-Options: nosniff`,
`Referrer-Policy: no-referrer`, `X-Frame-Options: DENY` und
`Cross-Origin-Opener-Policy: same-origin`; HTML wird nie zwischengespeichert. Fehler kommen
als `application/problem+json` (RFC 9457) mit `status`, `code` und einem deutschen `detail`.

## Leistung

Musterstadt ×20 sind 1.117.539 Geräte und 2.710.604 Fakten. `just perf` lädt sie in eine
eigene Datenbank, fragt jede Frage 21-mal über HTTP und nimmt den Median; eine Antwort, die
nicht 200 ist, zählt als Fehler. Gemessen am 07.12.2026 auf einem Laptop (Apple M4 Pro,
PostgreSQL 18 in Docker):

| Frage | Budget | gemessen |
|---|---|---|
| eine Geräteseite | < 100 ms | 2 ms |
| Suche nach einer Kennung | < 100 ms | 1 ms |
| eine Seite der Fälligkeitsliste | < 500 ms | 4 ms (die nächsten), 18 ms (ein Jahr) |
| der Fristenhorizont | < 300 ms | 143 ms |
| alle Fristen neu herleiten | < 10 min | 21 s |

Zwei Dinge halten das so: `nameplated seed` lässt danach `VACUUM (ANALYZE)` laufen, damit der
Planer nicht auf leere Statistiken baut, und PostgreSQL in Docker braucht mehr als die
voreingestellten 64 MB `/dev/shm` für parallele Abfragen (`compose.yaml` setzt 512 MB).
