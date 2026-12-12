+++
title = "Pläne"
slug = "plaene"
description = "Zählerwechsel planen: fällige Geräte als Besuche je Monat, ein Besuch je Gebäude, Kapazität deines Teams, Szenarien und Fortschritt aus dem Register."
weight = 47

[extra]
group = "Verstehen"
+++

Ein Plan verteilt die Geräte einer [Abfrage](@/docs/queries.de.md) auf Monate, so dass jedes
vor dem Ende seiner Frist drankommt und kein Monat mehr Besuche hat, als dein Team schafft.
nameplate optimiert nichts. Es folgt festen Regeln und zeigt dir, was dabei herauskommt.

{{ <shot name="plan" alt="Ein Plan für die Gaszähler mit Frist 2027: 1.648 Geräte in 1.242 Besuchen über fünf Monate, keiner nach Frist, darunter die Szenarien" /> }}

## Was ein Plan wissen will

| Feld | Bedeutung |
|---|---|
| Titel | wofür der Plan ist, 1 bis 120 Zeichen |
| Anlass | `turnuswechsel`, `imsys`, `fernauslesung` oder `wartung` |
| Welche Geräte | eine Abfrage, etwa `frist:2027 sparte:gas`; der Plan besucht davon die heute eingebauten |
| Erster Monat | der Monat des ersten Besuchs, `2027-02` |
| Besuche je Monat | die Kapazität, 1 bis 100.000 |
| Zum Vergleich | eine zweite Kapazität, als Szenario daneben |
| Ein Besuch je Gebäude | an (Vorgabe): alle Geräte eines Hauses an einem Termin, über alle Sparten |
| Spätestens bis | kein Gerät nach diesem Tag, auch wenn seine Frist später endet |
| Ankündigung am | nur bei `imsys`: der Tag, an dem die Ankündigungen hinausgehen |

## Wie nameplate verteilt

1. Die Geräte werden zu Besuchen: je [Gebäude](@/docs/register.de.md#die-begriffe) einer, sonst
   je Platz. Die Frist eines Besuchs ist die früheste seiner Geräte.
2. Die Besuche werden nach ihrer Frist geordnet und Monat für Monat aufgefüllt, bis die
   Kapazität erreicht ist.
3. Endet der Monat eines Besuchs nach der Frist eines seiner Geräte, ist das Gerät **nach
   Frist**, mit den Tagen, um die es zu spät kommt. Ein Besuch, der in keinen der 120 Monate
   passt, steht ohne Monat da.

Bei `imsys` gilt MsbG § 37 Abs. 2: Der Messstellenbetreiber muss drei Monate vorher
ankündigen. Der erste Besuch fällt deshalb in den ersten vollen Monat drei Monate nach dem
Tag der Ankündigung. Der Plan zitiert die Vorschrift im Wortlaut.

## Szenarien

Neben dem Plan rechnet nameplate denselben Plan getrennt (ein Besuch je Platz) und, wenn du
eine zweite Kapazität angibst, mit dieser. Jedes Szenario nennt Geräte, Besuche, Monate und
Geräte nach Frist. „Übernehmen" setzt seine Einstellung.

## Entwurf und Festschreiben

Die Vorschau rechnet bei jeder Änderung neu und speichert nichts. Ein gespeicherter Plan ist
ein **Entwurf**: du kannst ihn ändern und löschen. **Festschreiben** rechnet den Plan ein
letztes Mal auf dem Stand des Registers, friert Besuche und Geräte ein und gibt ihm eine
Nummer: `P-1`, `P-2`, … Danach ändert sich der Plan nicht mehr, auch nicht durch einen
direkten Zugriff auf die Datenbank. Du kannst ihn nur **zurückziehen**, mit Kürzel und Grund.
Festschreiben und Zurückziehen tragen dein Kürzel (1 bis 16 Zeichen) und die Zeit.

Ein Plan ist Arbeitsstand, kein Fakt: er sagt, was ihr vorhabt, nicht was geschah.

## Fortschritt

Ein Besuch ist **erledigt**, wenn für jedes seiner Geräte nach dem Festschreiben ein Ausbau,
eine Eichung, eine Außerbetriebnahme oder eine Entsorgung erfasst wurde. Ein festgeschriebener
Plan zeigt dazu

- je Monat (Welle) Besuche, Geräte, erledigte Besuche und Geräte nach Frist,
- die offenen Besuche am Ende jedes Monats, laut Plan und laut Register,
- die nächsten 50 offenen Besuche mit ihren Geräten.

Im übrigen Register heißt ein Gerät **geplant**, wenn es einen offenen Besuch in einem
festgeschriebenen Plan hat. Die Geräteliste zeigt Plan und Monat, die Seite eines Geräts
seine Pläne, der Fristenhorizont die Zeile „davon geplant". `plan:P-3` findet die Geräte
eines Plans, `plan:nein` die ohne offenen Besuch. Liegt ein offener Besuch nach der Frist
eines seiner Geräte, ist das der [Befund](@/docs/findings.de.md) `nach-frist`.

## Auf der Kommandozeile

```console
$ nameplated plan new --title "Gaszähler 2027" --scope 'frist:2027 sparte:gas' --start 2027-02 --capacity 250 --compare 150
gebündelt, 250 im Monat        1.648 Geräte   1.242 Besuche    5 Monate      0 nach Frist
Frühester Monat: Februar 2027
Februar 2027        250 Besuche     313 Geräte
März 2027           250 Besuche     363 Geräte
April 2027          250 Besuche     309 Geräte
Mai 2027            250 Besuche     330 Geräte
Juni 2027           242 Besuche     333 Geräte

Szenarien
  gebündelt, 250 im Monat        1.648 Geräte   1.242 Besuche    5 Monate      0 nach Frist
  getrennt, 250 im Monat         1.648 Geräte   1.648 Besuche    7 Monate      0 nach Frist
  gebündelt, 150 im Monat        1.648 Geräte   1.242 Besuche    9 Monate      0 nach Frist
```

Mit `--save` wird daraus ein Entwurf. `nameplated plan commit <id> --by hu` schreibt ihn
fest, `nameplated plans` listet alle, `nameplated plan show P-1` zeigt einen. Alle Befehle
stehen unter [Kommandozeile](@/docs/command-line.de.md).

## In der API

| | |
|---|---|
| `GET /api/v1/plans` | alle Pläne: Entwürfe, festgeschriebene, zurückgezogene |
| `POST /api/v1/plans/preview` | die Vorschau zu Einstellungen, schreibt nichts |
| `POST /api/v1/plans` | einen Entwurf anlegen |
| `GET`, `PUT`, `DELETE /api/v1/plans/{id}` | einen Plan lesen (Id oder `P-3`), einen Entwurf ändern oder löschen |
| `POST /api/v1/plans/{id}/commit` | festschreiben, `{"by": "hu"}` |
| `POST /api/v1/plans/{id}/withdraw` | zurückziehen, `{"by": "hu", "why": "…"}` |

Schreiben braucht einen JSON-Body und, mit [Anmeldung](@/docs/sign-in.de.md), `nameplate:write`;
ohne Anmeldung nur von diesem Rechner, wie beim [Abgleich](@/docs/erp-import.de.md#uber-http). Eine abgelehnte Einstellung nennt ihr Feld in
`field`, etwa `capacity` oder `scope`. Für KI-Assistenten gibt es `list_plans` und
`get_plan`, nur lesend ([MCP](@/docs/mcp.de.md)).

## Grenzen

Ein Plan hat höchstens 250.000 Geräte. Er vergibt keine Termine an Personen; er sagt, welcher
Besuch in welchen Monat gehört. Die [Aufträge](@/docs/work-requests.de.md) dazu entstehen beim
Festschreiben.
