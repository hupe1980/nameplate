+++
title = "Schreibtisch"
description = "Fristenhorizont, Fälligkeitsliste, Gerät und Platz: was der Schreibtisch zeigt und wie du ihn mit Maus, Tastatur und Zeitreise bedienst."
weight = 20

[extra]
group = "Loslegen"
+++

Der Schreibtisch ist die Oberfläche des Registers. `nameplated serve` liefert ihn unter
derselben Adresse wie die [API](@/docs/api.md) aus; er liest nur über diese API und kann
nichts, was ein anderes System nicht auch könnte.

## Fristenhorizont

{{ <shot name="horizon" alt="Fristenhorizont von Stadtwerke Musterstadt" /> }}

Die Startseite zählt, wann die Eichfristen deines Bestands enden, je Bauart und Jahr: wie
viele Geräte überfällig sind, wie viele dieses Jahr fällig werden, welche keine Frist haben.
Je dunkler eine Zelle, desto mehr Geräte; die Zahl steht immer dabei. Ein Satz darüber nennt
die größte Welle. Jede Zahl ist ein Link auf die passende Fälligkeitsliste; die Pfeiltasten
springen von Zelle zu Zelle.

## Fälligkeitsliste

{{ <shot name="due" alt="Fälligkeitsliste, gefiltert auf überfällige Geräte" /> }}

Alle Geräte, deren Frist im gewählten Ausschnitt endet, nach dem letzten Tag sortiert:
überfällig, ein Jahr, eine Bauart, oder die nächsten zwölf Monate. Die Filter stehen als
Chips über der Liste und lassen sich einzeln entfernen; Lagergeräte blendest du mit einem
Schalter ein. Die Liste lädt beim Blättern nach, bis zum letzten Gerät.

## Gerät

{{ <shot name="device" alt="Gerät mit Urteil, Typenschild, Platz und Herleitung" /> }}

Oben das Urteil: gültig, endet bald, abgelaufen, vorzeitig beendet, oder keine Frist, und
warum. Darunter das **Typenschild** (Bauart, Seriennummer, DIN-Nummer, Kennzeichnung, Zeile
der Anlage 7), der **Platz** zum Stichtag, und **Warum?**: jeder Schritt der
[Herleitung](@/docs/herleitung.md) mit seiner Vorschrift, deren Wortlaut ein Klick aufklappt.
Ein Haken zeigt, dass die gespeicherte Frist mit einer frischen Herleitung übereinstimmt.

### Was das Register wann wusste

{{ <shot name="device-life" alt="Lebenslauf eines Geräts mit einer Korrektur" /> }}

Der **Lebenslauf** zählt jeden Fakt des Geräts auf, neueste zuerst. Eine Korrektur ersetzt
nichts: das Original bleibt durchgestrichen stehen, die Berichtigung darunter. „So war es
damals" öffnet die Seite mit dem Kenntnisstand direkt nach dieser Erfassung.

Der Regler darüber macht dasselbe stufenlos: jede Stufe ist eine Erfassung. Zieh ihn nach
links, und Urteil, Typenschild und Herleitung zeigen, was das Register zu diesem Zeitpunkt
wusste. Ein Hinweis oben sagt, dass du in der Vergangenheit bist.

## Platz

Eine Messlokation oder ein Standort: was dort zum Stichtag eingebaut ist, je Rolle, und wer
vorher dort war.

## Stichtag und Kenntnisstand

Die Leiste unter dem Kopf setzt beide [Zeitachsen](@/docs/register.md#zwei-zeitachsen) für
jede Seite. Beide stehen in der Adresse (`?on=2026-07-01&known_at=…`): ein Link zeigt dem
Empfänger genau, was du gesehen hast.

## Tastatur

| Taste | Wirkung |
|---|---|
| `⌘K`, `Strg+K` oder `/` | Suche: Gerätenummer, Seriennummer, DIN-Nummer, MeLo-ID, Standort oder externe Kennung |
| `↑ ↓ ← →` | im Fristenhorizont von Zelle zu Zelle |
| `Home`, `End`, `← →` | am Regler: erste Erfassung, jetzt, eine Stufe |
| `Tab` | durch alle Bedienelemente, mit sichtbarem Fokus |

## Barrierefreiheit und Sicherheit

Der Schreibtisch erfüllt WCAG 2.2 AA in hellem und dunklem Modus; ein Browser-Test prüft
jede Seite mit axe. Farbe trägt nie allein eine Aussage: jeder Zustand hat ein Wort und ein
Zeichen. Text aus Fakten erscheint immer als Text: wer `<script>` als Gerätenummer erfasst,
sieht `<script>`. Die Content Security Policy lässt nur Skripte vom eigenen Ursprung zu und
Stile nur mit der Nonce der Seite; kein Inline-Skript läuft.

Der Schreibtisch spricht Deutsch, mit „du", Daten wie 31.12.2026 und Zahlen wie 53.464.
