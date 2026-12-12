+++
title = "Herleitung"
slug = "herleitung"
description = "Wie nameplate eine Eichfrist nach MessEV § 34 bestimmt, Schritt für Schritt mit Wortlaut, und wo es auslegt."
weight = 50

[extra]
group = "Verstehen"
+++

## Die Schritte

1. **Die Frist.** Die Zeile der MessEV Anlage 7, oder eine Frist aus einer PTB-Bauartzulassung
   bis 2014 (`period`).
2. **Der Beginn.** Nach MessEV § 34 Abs. 1: die Eichung, das Inverkehrbringen oder die
   Kennzeichnung. Bei einer Kennzeichnung wird nach § 34 Abs. 2 Satz 2 vermutet, dass das Gerät im
   Jahr der Kennzeichnung in Verkehr gebracht wurde.
3. **Das Ende.** Das rechnerische Ende (BGB §§ 187, 188); bei Fristen ab einem Jahr erst das Ende
   dieses Jahres (§ 34 Abs. 2 Satz 1), bei kürzeren das Ende des Monats.
4. **Die Nacheichung.** Nach § 34 Abs. 1 Satz 3 beginnt die neue Frist mit dem Ablauf der alten, wenn
   rechtzeitig nachgeeicht wurde, sonst mit der Nacheichung; ein Jahr Nichtgebrauch zählt nicht.
5. **Die Verlängerung.** Ein Los, das die Stichprobe bestanden hat, wird ab dem Ende des Jahres
   verlängert, in dem die Prüfungen begannen (GM-VA SPV 1). Eine Folgeverlängerung setzt am Ende
   der vorigen an (MessEV § 35 Satz 1).
6. **Der Antrag.** Wer spätestens zehn Wochen vor Ablauf die Eichung beantragt, darf das Gerät bis
   zur Prüfung weiter verwenden (MessEG § 38).
7. **Das vorzeitige Ende.** MessEG § 37 Abs. 2 Nr. 1–5 beenden die Frist sofort.

Jeder Schritt erscheint in der Antwort mit seinem Wortlaut. `metering` rechnet die Fristen
nach § 34 unabhängig nach; weichen beide ab, lehnt nameplate mit `rule-disagreement` ab, statt
eines von beiden zu glauben.

## Wo nameplate auslegt

Ein Schritt, der auf Auslegung beruht, trägt `"inference": true` und im Rechner das Zeichen
**Auslegung**. Heute sind das:

| Wo | Auslegung |
|---|---|
| Zwei Ziffern ohne „M" | `19` ist 2019; zweistellige Jahre gelten als 1950–2049 |
| Anlage 7 Nr. 5.6.1 | elektronische Haushaltsgaszähler ohne Balgen fallen unter diese Zeile |
| Nichtgebrauch | „nachweislich" länger als ein Jahr: den Nachweis führt der Verwender, nameplate nimmt ihn als gegeben |
| Lose bis 50 Geräte | nicht stichprobenfähig, für jeden Plan (Anhang 2 beginnt bei 51) |
| Sicherer Prüfbeginn | die Formel aus Ersatz, Abstimmung und Ausbau bis Prüfung ist eine Planung, keine Vorschrift |
| Losnummer | das Jahr an Stelle 9–10 liest nameplate im Fenster 1950–2049 |
| Nacheichung nach vorzeitigem Ende | die neue Frist rechnet ab dem Tag der Nacheichung (MessEG § 37 Abs. 2) |

## Regelstand

Jede Antwort nennt, welcher Code und welche Fassung sie erzeugt hat: nameplate, `metering`,
MessEG, MessEV und GM-VA SPV mit Stand. Ändert sich eine Vorschrift, ändert sich der
Regelstand, und eine gespeicherte Antwort zeigt, nach welchem Stand sie gilt.
