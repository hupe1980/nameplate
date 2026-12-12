+++
title = "Abfragen"
slug = "abfragen"
description = "Eine Zeile findet Geräte: frist:2027 sparte:gas -hersteller:EMH. Dieselbe Abfrage im Schreibtisch, in der API, auf der Kommandozeile und per MCP."
weight = 35

[extra]
group = "Loslegen"
+++

Eine Abfrage ist eine Zeile Text, die sagt, welche Geräte du sehen willst:

```text
frist:2027 sparte:gas ist:eingebaut -hersteller:EMH
```

Das heißt: Gaszähler, deren Eichfrist 2027 endet, die eingebaut sind und nicht von EMH
stammen. Dieselbe Zeile gilt überall gleich: im Schreibtisch unter **Geräte** (und in der
Adresse, `/geraete?q=…`), in der API als `GET /api/v1/devices?q=…`, auf der Kommandozeile als
`nameplated find '…'` und für einen KI-Assistenten im Werkzeug `find_devices`. Einen Link auf
eine Abfrage kannst du verschicken: wer ihn öffnet, sieht dieselben Geräte.

## Die Regeln

- **Leerzeichen heißt und.** Jede Bedingung muss gelten.
- **Komma heißt oder.** `sparte:gas,wasser` sind Gas- oder Wasserzähler.
- **Ein Minus davor schließt aus.** `-ist:lager` sind die Geräte, die nicht auf Lager sind.
- **Ein Wort ohne Doppelpunkt** sucht Gerätenummer und Seriennummer: `E-0027706`.
- **`*` steht für beliebig viele Zeichen**, sonst muss der Text ganz passen: `bauart:Muster*`.
- **Anführungszeichen** halten einen Wert mit Leerzeichen zusammen: `bauart:"Musterzähler E3"`.
- Groß- und Kleinschreibung zählen nicht. `ae`, `oe`, `ue` und `ss` werden als Umlaut und ß
  gelesen: `befund:ueberfaellig` ist `befund:überfällig`.
- Ohne Abfrage siehst du alle Geräte im Bestand. Sortiert wird immer nach dem Tag, an dem die
  Frist fällig ist, Geräte ohne Frist zuletzt.

## Die Schlüssel

| Schlüssel | Werte | Beispiel |
|---|---|---|
| `frist:` | ein Jahr, ein Tag, ein Bereich mit `..` (offen an einem Ende), `Nm` für die nächsten N Monate ab dem Stichtag (1 bis 120), `keine` | `frist:2027`, `frist:31.12.2027`, `frist:2027..2029`, `frist:..2026`, `frist:6m`, `frist:keine` |
| `status:` | `gültig`, `läuft-ab`, `abgelaufen`, `vorzeitig`, `ohne-frist`, jeweils zum Stichtag | `status:abgelaufen,vorzeitig` |
| `ist:` | `eingebaut`, `lager` | `ist:eingebaut` |
| `sparte:` | `strom`, `gas`, `wasser`, `wärme`, nach der Zeile der Anlage 7 | `sparte:wärme` |
| `zeile:` | eine Nummer der Anlage 7; `5.6` umfasst auch `5.6.1`, `5.6.2` | `zeile:6.3` |
| `hersteller:` | die FLAG-Kennung des Herstellers | `hersteller:EMH` |
| `bauart:` | die Typbezeichnung | `bauart:"Musterzähler F16"` |
| `platz:` | eine MeLo-ID oder ein Standort | `platz:DE99999*` |
| `befund:` | ein [Befund](@/docs/findings.de.md): `überfällig`, `vorzeitig`, `erp`, `ohne-beginn`, `ohne-grundlage`, `auftrag`, `bald`, `nach-frist`, `lager` | `befund:überfällig` |
| `los:` | ein [Los](@/docs/lots.de.md) über seine Id: seine Mitglieder am Stichtag | `los:<bauart>.2027.0` |
| `plan:` | die Nummer eines festgeschriebenen [Plans](@/docs/plans.de.md) (auch zurückgezogen), `ja` für einen offenen Besuch in einem festgeschriebenen Plan, `nein` für keinen | `plan:P-3`, `plan:nein` |

Ein Tag steht als `31.12.2027` oder `2027-12-31`. Ein Bereich schließt beide Enden ein:
`frist:2027..2029` reicht vom 01.01.2027 bis zum 31.12.2029.

## Was nameplate gelesen hat

Die Antwort nennt die Abfrage so, wie nameplate sie verstanden hat, und jede Bedingung als
deutschen Satzteil. Im Schreibtisch stehen diese als Chips unter dem Feld; ein ✕ nimmt eine
Bedingung heraus. Die Gesamtzahl steht über der Liste, die Liste lädt beim Blättern nach.

{{ <shot name="devices" alt="Geräte zur Abfrage frist:2027 ist:eingebaut -hersteller:EMH, mit drei Chips und der Liste" /> }}

## Wenn nameplate eine Abfrage nicht versteht

nameplate rät nicht. Eine Abfrage, die es nicht lesen kann, lehnt es als Ganzes ab, und
nennt die Stelle, an der es hakt, und das nächste bekannte Wort:

```console
$ nameplated find 'frsit:2027'
Abgelehnt (query-invalid): Den Schlüssel „frsit“ gibt es nicht. Es gibt frist, status, ist, sparte, zeile, hersteller, bauart, platz, befund, plan, los. Meintest du „frist“?
  frsit:2027
  ^
```

Im Schreibtisch ist die Stelle unterstrichen, und ein Knopf setzt das vorgeschlagene Wort ein.

{{ <shot name="devices-refused" alt="Eine abgelehnte Abfrage: frsit ist rot unterstrichen, darunter der Vorschlag frist" /> }}

Eine Abfrage hat höchstens 1.000 Zeichen und 20 Bedingungen, eine Bedingung höchstens
200 Werte.

## In der API

```console
$ curl -s 'localhost:8080/api/v1/devices?q=befund:vorzeitig&limit=2' | jq -c '{query, total, terms: [.terms[].label], next_cursor}'
{"query":"befund:vorzeitig","total":84,"terms":["Befund Eingebaut, Eichfrist vorzeitig beendet"],"next_cursor":"2025-01-15_015678de-8c10-7b26-a20c-e509714002f1.c64e3c44"}
```

Die Gesamtzahl steht nur auf der ersten Seite. Die nächste Seite holst du mit `cursor` und
derselben Abfrage; ein Cursor einer anderen Abfrage wird abgelehnt. Eine Ablehnung ist ein
[Problem](@/docs/api.de.md#grundregeln) mit `position` (das Zeichen, ab 1) und `hint`:

```json
{ "status": 400, "code": "query-invalid", "position": 1, "hint": "frist",
  "detail": "Den Schlüssel „frsit“ gibt es nicht. Es gibt frist, status, ist, sparte, zeile, hersteller, bauart, platz, befund, plan, los. Meintest du „frist“?" }
```
