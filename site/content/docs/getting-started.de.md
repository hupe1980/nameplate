+++
title = "Einstieg"
slug = "einstieg"
description = "In fünf Minuten vom leeren Rechner zum Register mit 48.000 Zählern: Datenbank, Schema, Musterstadt, Desk."
weight = 10

[extra]
group = "Loslegen"
+++

Du brauchst Rust 1.94.1 oder neuer, Node.js 26 oder neuer und Docker (oder ein eigenes
PostgreSQL 18). `just doctor` sagt dir, was fehlt; `just dev` erledigt die Schritte 1 bis 4 in
einem Zug, den Desk mit Hot Reload.

## 1. Holen und bauen

```sh
git clone https://github.com/hupe1980/nameplate && cd nameplate
cargo build --release -p nameplated
(cd desk && npm ci && npm run build)     # der Desk, nach desk/dist
```

## 2. Die Datenbank

```sh
docker compose up -d                     # PostgreSQL 18 auf 127.0.0.1:55434
```

Das Compose-Setup legt zwei Rollen an: `nameplate_owner` besitzt das Schema,
`nameplate_app` darf nur lesen und Fakten anhängen. So ist es auch im Betrieb gedacht; siehe
[Betrieb](@/docs/operations.de.md).

```sh
export NAMEPLATE_OWNER_URL=postgres://nameplate_owner:nameplate_owner@127.0.0.1:55434/nameplate
export NAMEPLATE_DATABASE_URL=postgres://nameplate_app:nameplate_app@127.0.0.1:55434/nameplate
./target/release/nameplated schema       # legt das Schema an, als Eigentümer
```

## 3. Stadtwerke Musterstadt

Musterstadt ist ein erfundener Messstellenbetreiber: 48.000 Strom-, Gas-, Wasser- und
Wärmezähler mit Einbau, Tausch, Nacheichung, Stichprobenlosen und Korrekturen, aus einem
festen Seed reproduzierbar.

```sh
./target/release/nameplated seed         # ×1, Seed 1; --scale 20 für knapp eine Million
```

## 4. Der Desk

```sh
./target/release/nameplated serve
```

Öffne <http://127.0.0.1:8080>. Der [Fristenhorizont](@/docs/desk.de.md) zeigt, wann
die Eichfristen enden; ein Klick auf eine Zahl führt zur Liste, ein Klick auf ein Gerät zu
seiner Herleitung. `⌘K` (oder `Strg+K`) sucht.

## 5. Ein eigener Fakt

Alles, was das Register weiß, kam als [Fakt](@/docs/register.de.md). Zum Beispiel: ein Zähler
wird ausgebaut.

```sh
device=$(curl -s localhost:8080/api/v1/devices/E-0005308 | jq -r .id)
jq -nc --arg id "$(uuidgen | tr A-Z a-z)" --arg device "$device" \
       --arg now "$(date -u +%FT%TZ)" --arg day "$(date +%F)" \
  '{id: $id, recorded_at: $now, effective: $day, source: "einstieg",
    kind: "removed", device: $device}' \
  | ./target/release/nameplated record
```

Die Seite des Geräts zeigt den Ausbau im Lebenslauf; seine Frist wurde im selben Zug neu
hergeleitet. Fakten kommen auch über die [API](@/docs/api.de.md).

## Nur eine Frist?

Für eine einzelne Frist brauchst du kein Register: der [Rechner](@/calculator.de.md) läuft im
Browser, die [Kommandozeile](@/docs/command-line.de.md) im Terminal.

```console
$ nameplate eichfrist 6.3 M19
Die Eichfrist endet am 31.12.2027.
```
