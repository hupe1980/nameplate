+++
title = "Schreibtisch"
slug = "schreibtisch"
description = "Fristenhorizont, Befunde, Geräte, Platz, Pläne, Aufträge, Lose, Gateways und Abgleich: was der Schreibtisch zeigt und wie du ihn mit Maus, Tastatur und Zeitreise bedienst."
weight = 20

[extra]
group = "Loslegen"
+++

Der Schreibtisch ist die Oberfläche des Registers. `nameplated serve` liefert ihn unter
derselben Adresse wie die [API](@/docs/api.de.md) aus; er liest nur über diese API und kann
nichts, was ein anderes System nicht auch könnte.

## Fristenhorizont

{{ <shot name="horizon" alt="Fristenhorizont von Stadtwerke Musterstadt" /> }}

Die Startseite zählt, wann die Eichfristen deines Bestands enden, je Bauart und Jahr: wie
viele Geräte überfällig sind, wie viele dieses Jahr fällig werden, welche keine Frist haben.
Je dunkler eine Zelle, desto mehr Geräte; die Zahl steht immer dabei. Ein Satz darüber nennt
die größte Welle, eine Zeile darüber die drei dringendsten [Befunde](@/docs/findings.de.md). Jede
Zahl ist ein Link auf die passenden Geräte, als [Abfrage](@/docs/queries.de.md): die Zelle
„Musterzähler E3, 2027" öffnet `hersteller:XMA bauart:"Musterzähler E3" frist:2027`. Die
Pfeiltasten springen von Zelle zu Zelle. Gibt es festgeschriebene [Pläne](@/docs/plans.de.md), zählt
die Zeile „davon geplant", wie viele dieser Geräte einen offenen Besuch haben.

## Befunde

{{ <shot name="findings" alt="Befunde von Stadtwerke Musterstadt, das Dringendste zuerst" /> }}

Was du tun musst, das Dringendste zuerst: alle vierzehn [Prüfungen](@/docs/findings.de.md), jede mit
ihrer Zahl, seit wann sie gilt, dem ersten Schritt und den drei Geräten, die am längsten offen
sind. „Regel" klappt den Wortlaut der Vorschrift auf, „Geräte zeigen" öffnet die Geräte dazu.
Eine Prüfung, die nichts findet, steht trotzdem da, mit ○.

## Geräte

{{ <shot name="devices" alt="Geräte zur Abfrage frist:2027 ist:eingebaut -hersteller:EMH" /> }}

Eine Zeile oben, eine Liste darunter. Du schreibst eine [Abfrage](@/docs/queries.de.md) wie
`frist:2027 sparte:gas -ist:lager` und drückst Enter; nameplate antwortet mit der Zahl der
Geräte, der Liste nach Fälligkeit und jeder Bedingung als Chip, den ein ✕ entfernt. Jede Zeile
trägt Status, Befunde und, wenn es geplant ist, Plan und Monat. Die Abfrage steht in der Adresse (`/geraete?q=…`), ein Link zeigt
also dieselben Geräte. „Wie frage ich?" klappt die Schlüssel und Beispiele auf, jedes ein Link.
Versteht nameplate eine Abfrage nicht, unterstreicht es die Stelle und schlägt das nächste
Wort vor.

## Gerät

{{ <shot name="device" alt="Gerät mit Urteil, Typenschild, Platz und Herleitung" /> }}

Oben das Urteil: gültig, endet bald, abgelaufen, vorzeitig beendet, oder keine Frist, und
warum, und darunter die **Befunde** des Geräts mit Vorschrift und erstem Schritt und die
**Pläne**, in denen es einen Besuch hat. Dann das
**Typenschild** (Bauart, Seriennummer, DIN-Nummer, Kennzeichnung, Zeile der Anlage 7), der
**Platz** zum Stichtag, und **Warum?**: jeder Schritt der
[Herleitung](@/docs/derivation.de.md) mit seiner Vorschrift, deren Wortlaut ein Klick aufklappt.
Ein Haken zeigt, dass die gespeicherte Frist mit einer frischen Herleitung übereinstimmt.
Bei einem Smart-Meter-Gateway folgt „Betrieb (imsys)": sein letzter Zustand und die Zähler,
die es hört.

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
vorher dort war. Gehört der Platz zu einem Gebäude, stehen die anderen Plätze des Hauses
darunter.

## Pläne

{{ <shot name="plan" alt="Ein neuer Plan: links die Einstellungen, rechts Zahlen, Besuche je Monat gegen die Kapazität und die Szenarien" /> }}

Links die Einstellungen eines [Plans](@/docs/plans.de.md), rechts die Vorschau, die bei jeder
Änderung neu rechnet: Geräte, Besuche, Monate, Geräte nach Frist, die Besuche je Monat gegen
die gestrichelte Kapazität (rot schraffiert: ein Monat mit Geräten nach Frist) und die
Szenarien, jedes mit „Übernehmen". Gespeichert wird ein Entwurf erst mit „Als Entwurf
speichern", festgeschrieben mit deinem Kürzel. Ein festgeschriebener Plan zeigt seine Wellen,
die offenen Besuche laut Plan und laut Register, die nächsten Besuche und seine
[Aufträge](@/docs/work-requests.de.md#auf-dem-schreibtisch).

## Lose

{{ <shot name="lots" alt="Lose: oben die rettbaren mit spätestem sicheren Prüfbeginn, darunter die, für die nur ein Tauschplan hilft" /> }}

Die [Lose](@/docs/lots.de.md), die eine Stichprobe retten kann, das dringendste zuerst. Beim
ersten Besuch fragt die Seite nach Bundesland und Wechseln pro Arbeitstag und merkt sich
beides in diesem Browser. Ein Los zeigt seinen Countdown, die Losakte zum Herunterladen, die
Homogenität und das Formular für den Bescheid.

## Gateways

Jedes Gateway, das [imsys](@/docs/gateways.de.md) meldet: Kennung, Gerät im Register,
Zertifikat, letzter Kontakt und gehörte Zähler. Die Filter oben, mit ihren Zahlen, zeigen nur
unbekannte, die mit Zertifikat, die stummen oder die mit fremden Zählern.

## Abgleich

{{ <shot name="import" alt="Abgleich: Vorschau einer Zählerliste mit vier neuen und sieben abgewiesenen Zeilen, nach Grund" /> }}

Hier liest du einen Export deines ERP gegen das Register. Wähle das Profil, zieh die
CSV-Datei hinein, und die Vorschau zeigt, was neu, geändert, umgezogen, ausgebaut,
unverändert oder abgewiesen ist. Die Abweisungen stehen nach Grund gruppiert, mit Spalte,
Wert und Zeilennummern, damit du sie im ERP findest. Geschrieben wird erst, wenn du mit
deinem Kürzel **Übernehmen** drückst. Was die Klassen heißen und welche Spalten ein Profil
liest, steht beim [Abgleich](@/docs/erp-import.de.md).

## KI-Vorschläge

Ist ein [Modell](@/docs/ai.de.md) eingerichtet, erscheinen violette Knöpfe mit ✦: **Fragen**
neben der Abfrage, **Profil vorschlagen** beim Abgleich, **Zeile vorschlagen** und
**Typenschild prüfen** auf der Seite eines Geräts. Was das Modell vorschlägt, steht in einem
violetten Kasten mit dem Namen des Modells und dem Hinweis „KI-generiert“; nameplate hat es
schon geprüft. Übernommen wird es erst, wenn du es mit deinem Kürzel bestätigst. Ohne Modell
gibt es keinen dieser Knöpfe.

## Stichtag und Kenntnisstand

Die Leiste unter dem Kopf setzt beide [Zeitachsen](@/docs/register.de.md#zwei-zeitachsen) für
jede Seite. Beide stehen in der Adresse (`?on=2026-07-01&known_at=…`): ein Link zeigt dem
Empfänger genau, was du gesehen hast.

## Tastatur

| Taste | Wirkung |
|---|---|
| `⌘K`, `Strg+K` oder `/` | Suche: Gerätenummer, Seriennummer, DIN-Nummer, MeLo-ID, Standort oder externe Kennung; mit Doppelpunkt eine [Abfrage](@/docs/queries.de.md), etwa `befund:bald` |
| `Enter` im Feld „Abfrage" | die Geräte zur Abfrage |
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
