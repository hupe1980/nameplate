+++
title = "Register"
slug = "register"
description = "Der Bestand als Fakten: Bauart, Gerät, Platz, Einbau. Zwei Zeitachsen, Korrekturen statt Überschreiben, und für jedes Gerät seine Eichfrist mit Herleitung."
weight = 40

[extra]
group = "Verstehen"
+++

Ein Messstellenbetreiber muss für jeden Zähler wissen, bis wann er ihn verwenden darf. Die
Antwort hängt an Dingen, die über Jahre und aus vielen Systemen kommen: Bauart, Kennzeichnung,
Einbau, Nacheichung, Stichprobenlos, Tausch. Und an Fehlern darin, die später auffallen.
Das Register `nameplated` führt all das als **Fakten** und leitet aus ihnen für jedes Gerät die
Eichfrist her, mit derselben [Regel](@/docs/derivation.de.md) wie der Rechner.

## Die Begriffe

| Begriff | Was es ist |
|---|---|
| **Bauart** | Hersteller (FLAG nach DIN 43863-5, z. B. `EMH`) und Typbezeichnung, dazu die Zeile der Anlage 7, eine Frist aus einer PTB-Bauartzulassung oder [nicht eichpflichtig](#nicht-eichpflichtig) |
| **Gerät** | ein Exemplar einer Bauart: Seriennummer, Gerätenummer des Betreibers, optional DIN-43863-5-Identifikationsnummer, Kennzeichnung (`M19`) und Kennungen anderer Systeme |
| **Platz** | wo ein Gerät eingebaut ist: eine Messlokation (MeLo-ID, 33 Zeichen) oder ein eigener Standortschlüssel, etwa für Wasser- und Wärmezähler ohne MeLo |
| **Gebäude** | ein Schlüssel, der Plätze eines Hauses zusammenfasst, etwa das Anschlussobjekt des ERP (SAP `HAUS`): 1 bis 64 Zeichen aus Buchstaben, Ziffern und `-_./`, nie eine Adresse. Ein [Plan](@/docs/plans.de.md) besucht ein Gebäude einmal |
| **Einbau** | ein Gerät an einem Platz in einer Rolle: `meter`, `gateway`, `transformer`, `auxiliary` oder `control`. Je Platz und Rolle ist zu jedem Tag höchstens ein Gerät eingebaut |
| **Fakt** | eine Sache, die geschehen ist, so wie das Register sie erfuhr |

## Fakten

Alles kommt als Fakt im Vertrag `nameplate.fact/1`, einzeln oder als Liste von höchstens
10.000. Jeder Fakt hat:

| Feld | Bedeutung |
|---|---|
| `id` | eine UUID, die du vergibst (am besten v7); derselbe Fakt zweimal ist kein Fehler, ein anderer unter derselben Id schon |
| `effective` | der Tag, an dem es geschah: die Achse **Stichtag** |
| `recorded_at` | wann das Register es erfuhr: die Achse **Kenntnisstand**; nur vorwärts |
| `source` | wer es sagt: ein Kürzel, ein System, ein Befehl, nie ein Name oder eine Adresse |
| `kind` | was geschah, mit seinen eigenen Feldern |

Elf Arten gibt es:

| `kind` | Felder | Bedeutung |
|---|---|---|
| `bauart-recorded` | `bauart`, `flag`, `designation`, `row`, `period` oder `exempt`, `approval` | eine Bauart und ihre Frist |
| `device-received` | `device`, `bauart`, `serial`, `number`, `din`, `marking`, `verified`, `placed_on_market`, `external_ids` | ein Gerät kommt ins Lager |
| `installed` | `device`, `place`, `role`, `building` | eingebaut; `building` ist optional und gilt für den Platz, bis ein späterer Einbau ein anderes nennt |
| `removed` | `device` | ausgebaut |
| `eichung` | `device`, `unused_over_a_year` | nachgeeicht (MessEV § 34 Abs. 3); ist sonst kein Fristbeginn bekannt, beginnt mit ihr die Frist |
| `eichung-applied` | `device`, `checked` | Eichung beantragt (MessEG § 38) |
| `lot-extended` | `device`, `tests_began`, `years`, `decided`, `lot` | Stichprobenlos bestanden (GM-VA SPV) |
| `early-end` | `device`, `ground` | Frist vorzeitig beendet (MessEG § 37 Abs. 2 Nr. 1–5) |
| `retired` | `device` | außer Betrieb |
| `disposed` | `device` | entsorgt; seine Gerätenummer wird frei |
| `corrected` | `corrects`, `replacement` | berichtigt einen früheren Fakt, oder zieht ihn zurück |

```json
{ "id": "0193f1d2-7c4a-7b21-9e3a-5c1d2e3f4a5b",
  "recorded_at": "2026-11-02T09:14:00Z", "effective": "2026-10-30",
  "source": "sap", "kind": "installed",
  "device": "0126ad18-c250-71a8-8612-173bf5d1682b",
  "place": "DE9999901234500000000000000012850", "role": "meter" }
```

## Zwei Zeitachsen

Jede Frage an das Register hat zwei Daten. Der **Stichtag** fragt, was an einem Tag galt:
„Was war am 1. Juli eingebaut?“ Der **Kenntnisstand** fragt, was das Register zu einem
Zeitpunkt wusste: „Was hätten wir am 1. Juli geantwortet?“ Ohne Angabe gilt heute und alles,
was bekannt ist.

Der Unterschied zählt, sobald etwas nachgetragen oder berichtigt wird. Ein Einbau vom
30. Oktober, erfasst am 2. November, war am 31. Oktober schon wahr, aber noch nicht bekannt.
Wer am 31. Oktober eine Liste verschickt hat, kann mit dem Kenntnisstand genau diese Liste
wieder erzeugen.

## Korrekturen statt Überschreiben

Nichts im Register wird geändert oder gelöscht. Ein Fehler wird mit `corrected` behoben: der
neue Fakt nennt den alten und bringt seinen Ersatz, oder keinen, wenn der alte nie hätte
erfasst werden dürfen. Das Original bleibt im Lebenslauf sichtbar, durchgestrichen, mit dem
Zeitpunkt der Berichtigung daneben.

```json
{ "id": "…", "recorded_at": "2017-09-19T11:04:00Z", "effective": "2017-03-10",
  "source": "pruefung", "kind": "corrected", "corrects": "<id des Fakts mit M16>",
  "replacement": { "kind": "device-received", "…": "…", "marking": "M17" } }
```

Eine Korrektur muss die Art ihres Originals behalten (`correction-kind`); aus einem Einbau
wird kein Ausbau.

## Identität

Ein Gerät ist dasselbe Gerät, wenn FLAG und Seriennummer gleich sind. Dazu prüft das Register:

- Die **Gerätenummer** des Betreibers ist eindeutig unter allen Geräten, die nicht entsorgt
  sind; nach `disposed` darf ein neues Gerät sie tragen.
- Die **Identifikationsnummer** nach DIN 43863-5 ist eindeutig, und ihre FLAG und
  Seriennummer müssen zu denen des Geräts passen (`identification-mismatch`). Den
  Fertigungsblock liest nameplate als Byte in zwei Hex-Ziffern (`00`–`FE`) und speichert ihn
  groß, ohne Leerzeichen: `1 emh 0a 12345678` wird `1EMH0A12345678`.
- **Kennungen anderer Systeme** (`{"owner": "sap", "kind": "equipment", "id": "4000005308"}`)
  sind je Eigentümer, Art und Wert eindeutig; höchstens 16 je Gerät.

Passt etwas nicht, lehnt das Register ab und sagt warum. Es führt nie zwei Datensätze still
zusammen und rät nie, welcher stimmt.

## Die Frist eines Geräts

Bei jedem Fakt leitet das Register die Eichfrist des betroffenen Geräts neu her und speichert
sie mit einem Digest ihrer Eingaben und dem **Regelstand**: welche Fassung von nameplate,
`metering`, MessEG, MessEV und GM-VA SPV sie ergab. Die Geräteseite rechnet bei jedem Aufruf
nach und zeigt, ob die gespeicherte Frist noch stimmt.

Ändert sich die Regel, etwa mit einer neuen Fassung der MessEV, rechnet
`nameplated rederive` jede Frist neu. Ohne `--apply` berichtet es nur, wie viele Geräte sich
ändern würden und in welche Richtung (`55.973 Geräte geprüft in 1.0 s: 0 weichen ab (0 früher
fällig, 0 später)`); mit `--apply` schreibt es.

| Zustand | Bedeutung |
|---|---|
| `valid` | die Frist läuft, und es bleiben mehr als zwei Kalenderjahre |
| `expiring` | sie liegt in ihren letzten zwei Kalenderjahren: jetzt Stichprobe oder Tausch planen (ein Antrag geht ab zwei Jahren vor Ablauf, MessEV § 35) |
| `expired` | der letzte verwendbare Tag ist vorbei |
| `ended-early` | sie endete vorzeitig (MessEG § 37 Abs. 2) |
| `no-frist` | die Bauart hat keine Frist (z. B. Smart-Meter-Gateway), ist nicht eichpflichtig, oder kein Fristbeginn ist bekannt; der Grund steht dabei |

## Nicht eichpflichtig

Nicht alles an einem Zählerplatz ist ein Messgerät: Steuerbox, CLS-Modem,
Rundsteuerempfänger. Solche Bauarten erfasst du mit `exempt` statt `row` oder `period`, und
dem Grund in einem Satz:

```json
{ "kind": "bauart-recorded", "bauart": "…", "flag": "XMC", "designation": "Steuerbox S1",
  "exempt": "Steuerbox, kein Messgerät" }
```

Ihre Geräte stehen im Register wie jedes andere: Lebenslauf, Platz in der Rolle `control`
oder `auxiliary`, Gebäude, Pläne. Sie haben keine Frist und sind kein Befund `ohne-grundlage`.

Messwandler sind dagegen eichpflichtig, nur unbefristet (Anlage 7 Nr. 6.6): Bauart mit
`row` 6.6, eingebaut in der Rolle `transformer`, Status `no-frist`. Eine SIM-Karte ist kein
Gerät am Platz; ihre ICCID steht als externe Kennung am Modem oder Gateway
(`{"owner": "mobilfunk", "kind": "iccid", "id": "…"}`), und die Suche findet das Gerät über sie.

## Ablehnungen

Jede Ablehnung hat einen Code, das Feld und einen deutschen Satz. Die wichtigsten:

| Code | Wann |
|---|---|
| `fact-malformed`, `date-invalid` | kein gültiger Fakt |
| `fact-known` | unter dieser Id steht schon ein anderer Fakt |
| `recorded-backwards` | `recorded_at` liegt vor dem zuletzt erfassten Fakt |
| `bauart-unknown`, `device-unknown` | Bezug auf etwas, das (noch) nicht erfasst ist |
| `device-known`, `number-taken`, `identification-taken`, `external-id-taken` | die Identität gehört schon einem anderen Gerät |
| `identification-mismatch` | DIN-Nummer und Gerät passen nicht zusammen |
| `slot-taken` | an diesem Platz ist die Rolle zu diesem Tag besetzt |
| `building-malformed` | der Gebäudeschlüssel ist leer, zu lang oder enthält Leerzeichen oder andere Zeichen, etwa eine Adresse |
| `device-in-two-places` | das Gerät ist anderswo noch eingebaut |
| `before-receipt`, `removal-before-installation` | ein Datum vor dem, was es voraussetzt |
| `device-retired`, `device-disposed` | das Gerät ist außer Betrieb oder entsorgt |
| `correction-unknown`, `correction-kind` | die Korrektur nennt keinen bekannten Fakt, oder ändert seine Art |
