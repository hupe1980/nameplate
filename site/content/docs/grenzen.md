+++
title = "Grenzen"
description = "Was nameplate bewusst nicht tut: keine Entscheidung statt der Eichbehörde, keine Anmeldung, keine Lose als eigene Einheit, nur Messgeräte der Versorgung."
weight = 120

[extra]
group = "Betreiben"
+++

nameplate ist vor 1.0. Die Verträge `nameplate.rule/1` und `nameplate.fact/1`, die API
`/api/v1` und das Datenbankschema können sich bis dahin ändern, ohne Migration.

- **Keine Entscheidung.** nameplate rechnet nach, was MessEG, MessEV und GM-VA SPV vorgeben.
  Ob eine Frist verlängert wird, entscheidet die Eichbehörde.
- **Keine Anmeldung, keine Rechte.** Das Register lauscht nur auf dieser Maschine. Wer es im
  Netz anbietet, stellt einen Proxy davor, der anmeldet (siehe [Betrieb](@/docs/betrieb.md)).
- **Keine Lose als eigene Einheit.** Die [Stichprobe](@/docs/stichprobe.md) rechnet für ein Los,
  das du beschreibst; im Register kommt ein bestandenes Los als `lot-extended` je Gerät an.
  Es zählt die letzte Verlängerung; eine Folgeverlängerung, die vom schon verlängerten Ende
  an zählt, rechnet nameplate nicht.
- **Nur Messgeräte der Versorgung.** Anlage 7 Nr. 5.5.1 bis 10.3: Wasser, Gas, Elektrizität,
  Wärme. Waagen, Zapfsäulen und andere Zeilen führt nameplate nicht.
- **Keine Personen.** Ein Fakt hat kein Feld für Namen oder Anschriften; ein Platz ist eine
  MeLo-ID oder ein eigener Schlüssel.
