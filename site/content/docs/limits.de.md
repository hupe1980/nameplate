+++
title = "Status und Grenzen"
slug = "grenzen"
description = "Wo nameplate steht und was es nicht tut: keine Entscheidung statt der Eichbehörde, keine Rollen, Fristen nur für Messgeräte der Versorgung."
weight = 120

[extra]
group = "Betreiben"
+++

## Status

**Experimentell, vor 1.0.** Die Verträge `nameplate.rule/1` und `nameplate.fact/1`, die API
`/api/v1` und das Datenbankschema können sich bis dahin ändern, ohne Migration; jede solche
Änderung steht im [CHANGELOG](https://github.com/hupe1980/nameplate/blob/main/CHANGELOG.md).

## Grenzen

- **Keine Entscheidung.** nameplate rechnet nach, was MessEG, MessEV und GM-VA SPV vorgeben.
  Ob eine Frist verlängert wird, entscheidet die Eichbehörde.
- **Lesen oder schreiben, keine feineren Rechte.** Die [Anmeldung](@/docs/sign-in.de.md) kennt
  zwei Scopes. Wer schreiben darf, darf alles schreiben; Rollen je Sparte oder Netzgebiet gibt
  es nicht.
- **Aufträge ohne Storno.** Der Vertrag `work-request@1` kennt noch keine Stornierung: einen
  gesendeten [Auftrag](@/docs/work-requests.de.md) eines zurückgezogenen Plans storniert ein Mensch
  beim Außendienst.
- **Gateways nur, wie imsys sie meldet.** nameplate behält den letzten Zustand je
  [Gateway](@/docs/gateways.de.md), keine Geschichte, und spricht selbst mit keinem Gateway.
- **Gleichartigkeit, soweit das Register sie kennt.** Ein [Los](@/docs/lots.de.md) fasst Geräte
  gleicher Bauart, gleichen Fristendes und gleicher Vorverlängerung zusammen. Revision,
  Messbereich, Fehlergrenzen und Softwarestand führt das Register nicht: die prüfst du selbst.
- **Fristen nur für Messgeräte der Versorgung.** Anlage 7 Nr. 5.5.1 bis 10.3: Wasser, Gas,
  Elektrizität, Wärme. Das Smart-Meter-Gateway (Nr. 6.8, nicht befristet) führt das Register
  ohne Frist, Steuerboxen, CLS-Module und Router als
  [nicht eichpflichtig](@/docs/register.de.md#nicht-eichpflichtig): mit Platz und Lebenslauf. Waagen, Zapfsäulen und andere Zeilen führt nameplate nicht.
- **KI schlägt nur vor.** Ein [Modell](@/docs/ai.de.md) entscheidet nichts und schreibt nichts:
  nameplate prüft jeden Vorschlag, ein Mensch übernimmt ihn. Ohne Modell fehlt nichts außer den
  Vorschlägen.
- **Keine Personen.** Ein Fakt hat kein Feld für Namen oder Anschriften; ein Platz ist eine
  MeLo-ID oder ein eigener Schlüssel.
