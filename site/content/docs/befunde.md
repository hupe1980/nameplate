+++
title = "Befunde"
description = "Neun Prüfungen über dem Register, das Dringendste zuerst: abgelaufene Eichfristen, fehlender Fristbeginn, Plan nach Frist. Mit Vorschrift und erstem Schritt."
weight = 45

[extra]
group = "Verstehen"
+++

Ein Befund ist etwas, um das sich jemand kümmern muss: ein Zähler, der nach Ablauf seiner
Eichfrist noch eingebaut ist, ein Gerät, dessen Fristbeginn niemand kennt. nameplate prüft das
Register zum Stichtag mit neun Prüfungen und ordnet sie nach Dringlichkeit. Jede nennt die
Vorschrift, die sie zu einem Befund macht, im Wortlaut, und den ersten Schritt.

{{ <shot name="findings" alt="Befunde von Stadtwerke Musterstadt: zuerst die eingebauten Geräte nach Ablauf der Eichfrist" /> }}

## Die neun Prüfungen

| | Befund | Wort | Vorschrift | Erster Schritt |
|---|---|---|---|---|
| ■ unzulässig | Eingebaut nach Ablauf der Eichfrist | `überfällig` | MessEG § 37 Abs. 1 Satz 1 Nr. 1 | sofort tauschen: Ausbau oder Nacheichung beauftragen |
| ■ unzulässig | Eingebaut, Eichfrist vorzeitig beendet | `vorzeitig` | MessEG § 37 Abs. 1 Satz 1 Nr. 2 | sofort tauschen; gilt es für ein Los, alle Geräte des Loses prüfen |
| ◆ Daten fehlen | ERP-Frist weicht von der Herleitung ab | `erp` | MessEV § 34 Abs. 2 Satz 1 | Herleitung mit dem ERP vergleichen |
| ◆ Daten fehlen | Kein Fristbeginn bekannt | `ohne-beginn` | MessEV § 34 Abs. 1 Satz 2 | Eichung, Inverkehrbringen oder Kennzeichnung nachtragen |
| ◆ Daten fehlen | Bauart ohne Grundlage für eine Eichfrist | `ohne-grundlage` | MessEV § 34 Abs. 1 Satz 1 | Zeile der Anlage 7 oder Frist der Zulassung erfassen |
| ◆ Daten fehlen | Rückmeldung aus dem Feld offen | `auftrag` | MessEG § 37 Abs. 2 Satz 1 Nr. 4 | Auftrag öffnen, Fehlendes erfassen, Zeile erneut übernehmen oder als erledigt zeichnen |
| ▲ Frist | Eingebaut, Eichfrist endet in sechs Monaten | `bald` | MessEG § 37 Abs. 1 Satz 1 Nr. 1 | Tausch oder Stichprobe einplanen |
| ▲ Frist | Geplanter Besuch nach dem Fristende | `nach-frist` | MessEG § 37 Abs. 1 Satz 1 Nr. 1 | Besuch in einen früheren Monat legen oder einen neuen Plan ziehen |
| ▲ Frist | Im Lager, Eichfrist abgelaufen | `lager` | MessEG § 37 Abs. 1 Satz 1 Nr. 1 | nicht einbauen: vorher nacheichen lassen oder ausmustern |

Im Einzelnen:

- **überfällig**: Das Gerät ist zum Stichtag eingebaut, und seine Eichfrist ist abgelaufen.
  Ein Gerät im Lager fällt unter `lager`.
- **vorzeitig**: Das Gerät ist eingebaut, und seine Eichfrist endete vorzeitig, etwa weil eine
  Stichprobe ein Los nicht bestanden hat (MessEG § 37 Abs. 2).
- **erp**: Der letzte [Abgleich](@/docs/abgleich.md#eichfrist-laut-erp) brachte eine Eichfrist
  aus dem ERP mit, und sie weicht von der Frist ab, die nameplate herleitet. Die Angabe des ERP
  bleibt eine Angabe: sie wird verglichen, nie zur Frist.
- **ohne-beginn**: Für das Gerät ist weder eine Eichung noch ein Inverkehrbringen noch eine
  Kennzeichnung erfasst, also kein Tag, an dem seine Frist beginnt. Erfasst du eine Eichung,
  beginnt mit ihr die Frist, und der Befund ist weg.
- **ohne-grundlage**: Eine Bauart hat weder eine Zeile der Anlage 7 noch eine Frist aus ihrer
  Zulassung. Der Befund gilt der Bauart, nicht jedem ihrer Geräte. Bis die Grundlage erfasst
  ist, gibt nameplate solchen Geräten keine Frist; die Grundfrist von zwei Jahren
  („soweit nicht etwas anderes bestimmt ist") ist ein Hinweis für dich, keine Herleitung. Ist
  die Bauart gar kein Messgerät, etwa eine Steuerbox, erfasse sie als
  [nicht eichpflichtig](@/docs/register.md#nicht-eichpflichtig); dann ist das kein Befund.
- **auftrag**: Eine Rückmeldung des Außendiensts zu einem [Auftrag](@/docs/auftraege.md#was-ein-mensch-pruft)
  ließ sich nicht vollständig erfassen: anderes Gerät ausgebaut, Bauart unbekannt, Zweifel an
  der Messrichtigkeit. Der Befund gilt dem beauftragten Gerät und endet, wenn die Zeile
  erneut übernommen oder als erledigt gezeichnet ist.
- **bald**: Das Gerät ist eingebaut, und seine Eichfrist endet innerhalb von sechs Monaten
  nach dem Stichtag. Zeit genug für einen Tausch oder eine Stichprobe.
- **nach-frist**: Das Gerät ist Mitglied eines festgeschriebenen [Plans](@/docs/plaene.md),
  und sein nächster offener Besuch liegt in einem Monat, der nach dem Ende seiner Frist endet,
  oder in keinem Monat. Der Befund gilt seit dem Tag der Festschreibung.
- **lager**: Das Gerät ist zum Stichtag nicht eingebaut, und seine Eichfrist ist abgelaufen
  oder vorzeitig beendet. Liegen darf es so; eingebaut wäre es sofort `überfällig`.

## Abgeleitet, nicht gespeichert

Befunde werden bei jeder Anfrage aus dem Register hergeleitet, wie die Frist selbst. Es gibt
nichts zu schließen oder auszublenden: ein Befund endet, wenn sich die Fakten ändern, die ihn
verursachen. Wer ein Gerät tauscht, erfasst den Ausbau, und der Befund ist weg. Eine Prüfung,
die nichts findet, steht trotzdem auf der Seite, mit ○; so siehst du, wonach gesucht wurde.

Jeder Befund nennt, **seit wann** er gilt: bei `überfällig` der Tag nach dem letzten Tag der
Frist, bei `bald` sechs Monate vor der Fälligkeit, bei `erp` der Tag des Abgleichs, bei `nach-frist` der Tag der Festschreibung, bei `lager`
der Tag nach dem Ende der Frist. Unter jeder
Prüfung stehen die drei Geräte (oder Bauarten), die am längsten offen sind.

## Von einem Befund zu den Geräten

Jedes Wort ist ein Wert für `befund:` in einer [Abfrage](@/docs/abfragen.md). `befund:überfällig
sparte:gas` sind die überfälligen Gaszähler; „Geräte zeigen" im Schreibtisch öffnet genau diese
Abfrage. In der Geräteliste trägt jede Zeile ihre Befunde, auf der Seite eines Geräts stehen
sie unter dem Urteil, mit Vorschrift und erstem Schritt. Der Fristenhorizont zeigt die drei
dringendsten über den Zahlen.

## Auf der Kommandozeile und in der API

```console
$ nameplated findings
Befunde am 02.11.2026: 5.737

■   2.043  Eingebaut nach Ablauf der Eichfrist · seit 01.01.2026
           MessEG § 37 Abs. 1 Satz 1 Nr. 1 · befund:überfällig
           → Sofort tauschen: Das Gerät darf so nicht verwendet werden. Ausbau oder Nacheichung beauftragen.
             E-0027706 · XMA Musterzähler F16 — fällig 31.12.2025, eingebaut in DE9999901234500000000000000023829
…
○       0  ERP-Frist weicht von der Herleitung ab
```

`GET /api/v1/findings` antwortet mit allen neun Prüfungen in dieser Reihenfolge, jede mit
`code`, `word`, `severity`, `title`, `rule` (Fundstelle und Wortlaut), `action`, `query`,
`subjects`, `devices`, `since` und den ältesten Fällen in `oldest`. Für KI-Assistenten heißt
dasselbe `list_findings` ([MCP](@/docs/mcp.md)).
