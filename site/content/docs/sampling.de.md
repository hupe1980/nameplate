+++
title = "Stichprobe"
slug = "stichprobe"
description = "Stichprobenverfahren nach GM-VA SPV berechnen: Plan A oder B, Spreizung, sicherer Prüfbeginn und ob ein Los rettbar ist."
weight = 60

[extra]
group = "Verstehen"
+++

> Die Entscheidung trifft die Eichbehörde. nameplate rechnet nach, was die GM-VA SPV vorgibt;
> den Bescheid ersetzt es nicht.

## Was gefragt ist

Ein Los gleichartiger Geräte nähert sich dem Ende seiner Eichfrist. Lässt sich die Frist per
Stichprobe verlängern, oder muss jedes Gerät gewechselt werden? Und wenn die Stichprobe
scheitert: reicht die Zeit dann noch für den Wechsel?

Hier rechnest du ein Los, das du selbst beschreibst. Aus dem Register stellt nameplate die
Lose selbst zusammen: [Lose](@/docs/lots.de.md).

## Die Eingaben

| Eingabe | Bedeutung |
|---|---|
| `device` | Geräteart: `electricity-induction`, `electricity-electronic`, `auxiliary`, `gas`, `water`, `heat`, `heat-part` |
| `category` | GM-VA SPV 4.1, 4.2 oder 4.3 |
| `size` | Geräte im Los (höchstens 150.000) |
| `years` | Kennzeichnungs- oder Eichjahre der Mitglieder; das früheste bindet das Los |
| `period_years` | die Eichfrist der Anlage 7 |
| `capacity_per_day` | Wechsel pro Arbeitstag |
| `state` | Bundesland, für die Feiertage (`NW`, `BY`, …) |

## Die Antwort

- **Urteil:** `savable`, `too-late` (der Stichtag liegt nach dem sicheren Prüfbeginn),
  `not-savable` (der Ersatz allein braucht schon mehr Zeit als bleibt) oder
  `not-sampleable` (Spreizung überschritten, Los zu klein, Plan nicht erlaubt).
- **Plan:** A (einfach, Anhang 2 Tabelle 1), A doppelt (Tabelle 2) oder B (Variablen,
  Anhang 3, mit p = 5(tᵢ−1)/(tᵢ+T) %).
- **Spätester sicherer Prüfbeginn:** das Fristende, minus dem Ersatz des ganzen Loses in
  Arbeitstagen (Montag bis Freitag ohne die Feiertage des Landes), minus einem Monat Abstimmung,
  minus der Zeit vom Ausbau bis zur Prüfung (sechs Monate für Elektrizität, 28 Tage sonst).
- **Bestes Fenster:** vom Antragsbeginn (zwei Jahre vor Ablauf, MessEV § 35) bis zum sicheren
  Prüfbeginn, im spätesten Jahr, das die längste Verlängerung bringt.

## Beispiel

4.812 Ferraris-Zähler, gekennzeichnet 2011, Frist 16 Jahre, 60 Wechsel am Tag in NRW:

```console
$ nameplate stichprobe --device electricity-induction --category 4.1 --size 4812 \
    --years 2011 --period-years 16 --capacity-per-day 60 --state NW
Spätester sicherer Prüfbeginn: 09.02.2027. Die Entscheidung trifft die Eichbehörde.
```

Plan A, Nr. 7: 125 Zähler, Ac 5, Re 6. Prüfbeginn 2026 verlängert bis 31.12.2031, Prüfbeginn
2027 bis 31.12.2032.

[Im Rechner öffnen](@/calculator.de.md)
