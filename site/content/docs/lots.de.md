+++
title = "Lose"
slug = "lose"
description = "Welche Lose die Stichprobe nach GM-VA SPV retten kann und bis wann die Prüfung beginnen muss: aus dem Register, mit Losakte und Bescheid."
weight = 55

[extra]
group = "Verstehen"
+++

> Die Entscheidung trifft die Eichbehörde. nameplate rechnet nach, was die GM-VA SPV vorgibt;
> den Bescheid ersetzt es nicht.

Ein Los gleichartiger Zähler nähert sich dem Ende seiner Eichfrist. Eine bestandene
[Stichprobe](@/docs/sampling.de.md) verlängert es um Jahre; wer zu spät beginnt, tauscht alles.
Unter **Lose** stellt nameplate die Lose selbst aus dem Register zusammen und zeigt für jedes
den spätesten sicheren Prüfbeginn als Countdown.

{{ <shot name="lot" alt="Ein Los von 3.134 elektronischen Zählern: rettbar, spätester sicherer Prüfbeginn 19.03.2027, bester Beginn bis dahin, verlängert bis 31.12.2029" /> }}

## Was ein Los ist

Ein Los sind die Geräte, die am Stichtag

- auf den Büchern und eingebaut sind,
- dieselbe Bauart haben (Hersteller, Typ, Zulassung),
- deren Eichfrist im selben Jahr endet, nicht vorzeitig, und
- die schon gleich oft per Stichprobe verlängert wurden.

Die Geräteart folgt aus der Zeile der Anlage 7: Nr. 6.1 und 6.2 Induktionszähler, 6.3 bis 6.5
elektronische Zähler, 5.5.1 und 5.5.2 Wasser, 5.6.1 bis 5.6.5 und 5.6.8 Gas, 7.1 und 7.2
Wärme. Für andere Zeilen kennt nameplate keine Stichprobe; die Liste sagt, wie viele Geräte
das betrifft. Geräte im Lager oder mit vorzeitig beendeter Frist gehören zu keinem Los; die
Seite eines Loses nennt, wie viele davon es sind.

## Die Liste

Du gibst einmal dein Bundesland (seine Feiertage zählen nicht als Arbeitstage) und die
Wechsel pro Arbeitstag an; der Schreibtisch merkt sie sich. Oben stehen die **rettbaren**
Lose, das mit dem frühesten sicheren Prüfbeginn zuerst, darunter die, für die nur noch ein
Tauschplan hilft: zu spät, nicht rettbar oder nicht stichprobenfähig (bis 50 Geräte).

## Ein Los

- **Spätester sicherer Prüfbeginn**, mit den Tagen bis dahin: so spät, dass ein
  durchgefallenes Los noch rechtzeitig getauscht werden kann.
- **Bester Prüfbeginn** und was jedes Startjahr an Verlängerung bringt.
- **Stichprobe**: Plan, Umfang, Ac und Re aus den Tabellen der GM-VA SPV.
- **Kategorie**: 4.1 für mechanische Messwerke und elektronische vor 2019, sonst 4.2; beides
  steht als *angenommen* da. Hat die Bauart ein bestandenes Qualifizierungsverfahren, wählst
  du 4.3.
- **Homogenität**: was nameplate geprüft hat (Bauart und Zulassung, Fristende, frühere
  Verlängerungen, Jahresspreizung) und was nur du prüfen kannst: Revision, Softwareversion,
  Messbereich, Fehlergrenzen, Prüfpunkte.
- Die **frühere Losnummern** der Mitglieder und die [Herleitung](@/docs/derivation.de.md), jede
  Vorschrift im Wortlaut.

„Geräte zeigen" öffnet die Mitglieder als Abfrage `los:<id>`; die Seite jedes Mitglieds
führt zurück zu seinem Los.

## Losakte

„Losakte (CSV)" lädt die Mitglieder so, wie die Prüfstelle sie für den Antrag braucht: eine
Zeile je Gerät, nach Seriennummer, mit Gerätenummer, Seriennummer, Hersteller, Typ,
Zulassung, Jahr, Fristende, Vorverlängerung, früheren Losen und Messlokation. Sie ist durch
Semikolon getrennt und UTF-8 mit BOM, öffnet sich also in Excel mit Umlauten. Gebäude und
fremde Kennungen stehen nicht darin. Eine Zelle, die mit `=`, `+`, `-` oder `@` beginnt,
bekommt ein `'` davor, damit keine Tabellenkalkulation sie als Formel liest.

## Bescheid

Kommt der Bescheid, erfasst du ihn einmal am Los: Tag des Bescheids, Jahr des
Prüfbeginns, Verlängerung in Jahren, Losnummer und dein Kürzel. nameplate schreibt je Gerät
eine Verlängerung (`lot-extended`) in einem Zug, alle oder keine, mit der Quelle
`bescheid:<kürzel>`. Jede Frist rückt nach derselben Regel wie bei einer einzelnen
Verlängerung, und das Los erscheint mit seinem neuen Fristende wieder in der Liste.

Hat sich das Los seit dem Laden der Seite verändert, weil ein Gerät ausgebaut oder ein neues
eingebaut wurde, lehnt nameplate ab (`lot-changed`). Lade dann neu und prüfe noch einmal. Wie
jede Erfassung nimmt nameplate den Bescheid nur über diese Maschine an.

## Auf der Kommandozeile und in der API

```console
$ nameplated lots --land NW --capacity 60
Lose am 02.11.2026 · NW · 60 Wechsel pro Arbeitstag
Die Entscheidung trifft die Eichbehörde.

XMB Beispielzähler eHZ-B · Fristende 31.12.2027 · 3.134 Geräte · Kategorie 4.2 · rettbar
   Spätester sicherer Prüfbeginn: 19.03.2027 (in 137 Tagen)
   Bester Prüfbeginn: 01.01.2027–19.03.2027 → verlängert bis 31.12.2029
   los:0125f6a1-8c00-71bb-94d8-d101b5b9c34d.2027.0
…
$ nameplated lot 0125f6a1-…2027.0 --land NW --capacity 60 --losakte los.csv
```

`GET /api/v1/lots?land=NW&capacity=60`, `GET /api/v1/lots/{id}`,
`GET /api/v1/lots/{id}/losakte.csv` und `POST /api/v1/lots/{id}/bescheid`
([API](@/docs/api.de.md)); für KI-Assistenten `list_lots` und `get_lot` ([MCP](@/docs/mcp.de.md)),
nur lesend.
