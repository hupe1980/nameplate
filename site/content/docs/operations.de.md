+++
title = "Betrieb"
slug = "betrieb"
description = "nameplated betreiben: das Container-Image, die Demo mit fieldlink, Einstellungen, Rollen in PostgreSQL, Proben, Logs und das Register im Netz."
weight = 110

[extra]
group = "Betreiben"
+++

`nameplated` ist ein einzelnes Programm ohne Zustand außerhalb von PostgreSQL. Du kannst es
neu starten, ersetzen oder mehrfach betreiben; alles Wissen liegt in der Datenbank.

## Container

Jede Version erscheint als Image für amd64 und arm64, mit eingebautem Schreibtisch, auf
distroless und ohne Shell, als Benutzer `nonroot`:

```sh
docker pull ghcr.io/hupe1980/nameplate-nameplated:0.5.0
gh attestation verify oci://ghcr.io/hupe1980/nameplate-nameplated:0.5.0 --owner hupe1980
```

Die Prüfung belegt mit Sigstore, dass das Image aus diesem Repository und seinem
Release-Workflow stammt; SBOM und Herkunftsnachweis (SLSA) hängen am Image selbst. Für
Kubernetes oder Compose ziehst du am besten über den Digest statt den Tag; 0.5.0 ist
`ghcr.io/hupe1980/nameplate-nameplated@sha256:eebf5a5ecf73c350609562abc5c473daf1be8783a405d688fce7a86f54427d72`.
Das Image startet `serve`, und weil es keine Shell hat, prüft `nameplated healthcheck` die
Probe selbst. `nameplated schema` und `nameplated seed` laufen im selben Image als einmalige
Container.

## Demo

`just demo` startet nameplate neben fieldlink 0.5.0, beide mit Stadtwerke Musterstadt und
einem gemeinsamen Identity-Provider, der RFC-9068-Tokens ausgibt:

| | Adresse |
|---|---|
| Schreibtisch und API | `http://127.0.0.1:8080` |
| fieldlink | `http://127.0.0.1:8090` |
| Rückmeldungen und imsys | `http://127.0.0.1:8280` |

`just rehearsal` spielt dann einen Plan durch, vom Festschreiben bis zum neuen Zähler im
Register ([Aufträge](@/docs/work-requests.de.md#mit-fieldlink)). Ist ein Port belegt, wählst du einen
anderen mit `NAMEPLATE_DEMO_PORT`, `NAMEPLATE_DEMO_HOOKS_PORT` oder `FIELDLINK_DEMO_PORT`.
`just demo-down` räumt alles ab. Jeder Schlüssel der Demo steht im Repository: nimm keinen
davon in Betrieb.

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
| `NAMEPLATE_HOOKS_BIND` | Adresse für [Rückmeldungen](@/docs/work-requests.de.md#ruckmeldungen) des Außendiensts und die Zustände der [Gateways](@/docs/gateways.de.md) | aus |
| `NAMEPLATE_WORK_HOOK_SECRET` / `_FILE` | Schlüssel `whsec_…` des Außendiensts | – |
| `NAMEPLATE_GATEWAY_HOOK_SECRET` / `_FILE` | Schlüssel `whsec_…` von imsys | – |
| `NAMEPLATE_AUTH_ISSUER`, `_AUDIENCE`, `_JWKS_FILE`, `NAMEPLATE_PUBLIC_URL` | [Anmeldung](@/docs/sign-in.de.md); alle vier oder keine | aus: nur Loopback |
| `NAMEPLATE_DEV_PUBLIC` | `true`: ohne Anmeldung an jeder Adresse, etwa im Container. Nur zum Entwickeln | `false` |
| `NAMEPLATE_ALLOW_HOSTS` | Hosts, die Ereignisse und Aufträge auch über `http://` bekommen, durch Komma getrennt | – |
| `NAMEPLATE_DESK_DIR` | der gebaute Schreibtisch | `desk/dist` |
| `NAMEPLATE_LOG` | Filter im `tracing`-Format, z. B. `info,nameplated=debug` | `info` |
| `NAMEPLATE_LOG_FORMAT` | `json` oder `text` | `json`, außer im Terminal |
| `NAMEPLATE_PROFILE_DIR` | Verzeichnis mit eigenen [Profilen](@/docs/erp-import.de.md#profile) (`*.toml`) für den Abgleich | – |
| `NAMEPLATE_WEBHOOK_URL` | Empfänger der [Ereignisse](@/docs/events.de.md#zugestellt-webhooks) | aus |
| `NAMEPLATE_WEBHOOK_SECRET` / `_FILE` | Schlüssel `whsec_…` zum Signieren | – |
| `NAMEPLATE_MODEL` | das Modell für [KI-Vorschläge](@/docs/ai.de.md), `<anbieter>:<modell>`: `anthropic`, `openai`, `gemini`, `chat` (jede Chat-Completions-API) | aus: nameplate schlägt nichts vor |
| `NAMEPLATE_MODEL_KEY` / `_FILE` | der Schlüssel des Anbieters; erscheint in keiner Antwort und keinem Log | – |
| `NAMEPLATE_MODEL_URL` | eine andere Adresse des Anbieters, etwa Ollama oder vLLM im eigenen Rechenzentrum; für `chat` Pflicht, für `openai` ohne Schlüssel genügt sie | die des Anbieters |
| `NAMEPLATE_MODEL_EFFORT` | wie viel ein Modell vor der Antwort nachdenkt: `none`, `minimal`, `low`, `medium`, `high` | die des Modells |
| `NAMEPLATE_MODEL_PROCESSOR` | `true`, wenn der Anbieter dein Auftragsverarbeiter ist: dann sieht er Fotos und ganze Zeilen | `false` |
| `NAMEPLATE_WORK_URL` und `NAMEPLATE_WORK_*` | Empfänger der [Aufträge](@/docs/work-requests.de.md#einstellungen) und sein Token | aus: Schattenbetrieb |

## PostgreSQL

nameplate braucht PostgreSQL 18 und zwei Rollen:

- **`nameplate_owner`** besitzt Schema und Tabellen. Nur `nameplated schema` verbindet sich
  so. Ein zweiter Lauf erkennt das Schema an seinem Fingerabdruck und lässt es stehen; das
  Schema einer anderen Version lehnt er ab. Migrationen gibt es vor 1.0 nicht.
- **`nameplate_app`** ist die Rolle im Betrieb. Sie darf lesen und Fakten anhängen, aber keinen
  Fakt ändern oder löschen und kein Schema anfassen. Das Register ist auch dann nur
  anhängend, wenn jemand im Code einen Fehler macht. Die Statistiken der Pläne pflegen
  darf sie (`MAINTAIN`), damit PostgreSQL nach dem Festschreiben nicht raten muss.

`deploy/postgres/init.sql` legt die Laufzeitrolle an; `compose.yaml` zeigt ein vollständiges
Setup für die Entwicklung. Ausschlussbedingungen in der Datenbank stellen sicher, dass nie zwei
Geräte zugleich denselben Platz in derselben Rolle besetzen, auch bei gleichzeitigen Schreibern.

## Proben

Die Proben antworten auf einer eigenen Adresse, nie auf der öffentlichen: ein Browser
erreicht keine Probe, eine Probe keinen Schreibtisch.

| Pfad | Antwort |
|---|---|
| `GET /livez` | `200 {"name": "nameplated", "version": "0.5.0"}`, solange der Prozess lebt |
| `GET /readyz` | `200 {"ready": true, "probes": {"postgres": {"state": "up"}}, "info": {…}}`, sonst `503` mit dem, worauf es wartet; `info.webhook` zeigt die Zustellung der Ereignisse, `info.work` die der Aufträge |

Die Datenbank wird alle fünf Sekunden geprüft. Fällt sie aus, wird `/readyz` `503`, und
die API antwortet mit `503 store-unavailable` statt zu hängen.

## Herunterfahren

Auf `SIGTERM` oder `Strg+C` nimmt `nameplated` keine neuen Verbindungen mehr an, lässt laufende
Anfragen bis zu zwei Sekunden ausreden und beendet sich.

## Logs

Ein Ereignis je Zeile, als JSON, mit Zeitpunkt, Stufe, Ziel und Feldern; im Terminal lesbar
als Text. Der Inhalt von Fakten steht nie im Log.

## Im Netz

Ohne [Anmeldung](@/docs/sign-in.de.md) bindet `nameplated` nur an Loopback-Adressen und
verweigert den Start an jeder anderen (`NotLoopback`). Mit Anmeldung darf es an jeder Adresse
lauschen; TLS übernimmt ein Reverse Proxy wie Caddy oder nginx davor.

Im Container ist Loopback nicht die des Rechners: wer den Port nach außen gibt, muss an
`0.0.0.0` binden. Ohne Anmeldung geht das nur mit `NAMEPLATE_DEV_PUBLIC=true`, nie aus
Versehen: der Start warnt, `/readyz` meldet es unter `info.exposure`, und mit Anmeldung
zusammen lehnt nameplated den Schalter ab. Gib einen solchen Port nur auf `127.0.0.1` frei.

Ereignisse und Aufträge gehen nur über `https://` hinaus, an diese Maschine auch über
`http://`. Im eigenen Netz, etwa zwischen Compose-Diensten, nennst du die Hosts dafür in
`NAMEPLATE_ALLOW_HOSTS`.

Jede Antwort trägt eine strikte Content Security Policy, `X-Content-Type-Options: nosniff`,
`Referrer-Policy: no-referrer`, `X-Frame-Options: DENY` und
`Cross-Origin-Opener-Policy: same-origin`; HTML wird nie zwischengespeichert. Fehler kommen
als `application/problem+json` (RFC 9457) mit `status`, `code` und einem deutschen `detail`.

## Leistung

Musterstadt ×20 sind 1.117.261 Geräte und 2.711.259 Fakten. `just perf` lädt sie in eine
eigene Datenbank, fragt jede Frage 21-mal über HTTP und nimmt den Median; eine Antwort, die
nicht 200 ist, zählt als Fehler. Gemessen am 07.12.2026 auf einem Laptop (Apple M4 Pro,
PostgreSQL 18 in Docker):

| Frage | Budget | gemessen |
|---|---|---|
| eine Geräteseite | < 100 ms | 4 ms |
| Suche nach einer Kennung | < 100 ms | 1 ms |
| die erste Seite aller Geräte, mit Gesamtzahl | < 500 ms | 29 ms |
| `frist:2030` | < 500 ms | 58 ms |
| `befund:überfällig sparte:gas` | < 500 ms | 147 ms |
| `bauart:Muster* -hersteller:XMA ist:eingebaut` | < 500 ms | 374 ms |
| alle Befunde mit den ältesten Fällen | < 500 ms | 363 ms |
| der Fristenhorizont | < 300 ms | 145 ms |
| alle Lose, bewertet | < 1 s | 375 ms |
| ein Los | < 500 ms | 214 ms |
| die Losakte des größten Loses | < 2 s | 291 ms |
| `los:<id>`, mit Gesamtzahl | < 500 ms | 267 ms |
| ein Plan über 188.411 Geräte, Vorschau | < 2 s | 639 ms |
| `plan:P-1`, mit Gesamtzahl | < 500 ms | 223 ms |
| alle Befunde, mit diesem Plan | < 500 ms | 464 ms |
| der Fristenhorizont, mit diesem Plan | < 300 ms | 149 ms |
| ein Bescheid für 4.821 Geräte (einmal) | < 10 s | 2,0 s |
| alle Fristen neu herleiten | < 10 min | 29 s |

Zwei Dinge halten das so: `nameplated seed` lässt danach `VACUUM (ANALYZE)` laufen, damit der
Planer nicht auf leere Statistiken baut, und PostgreSQL in Docker braucht mehr als die
voreingestellten 64 MB `/dev/shm` für parallele Abfragen (`compose.yaml` setzt 512 MB).
