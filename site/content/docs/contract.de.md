+++
title = "Vertrag nameplate.rule/1"
slug = "vertrag"
description = "Eine Anfrage, eine Antwort, JSON: dieselben Bytes im Browser, auf der Kommandozeile und in Rust."
weight = 100

[extra]
group = "Anbinden"
+++

Eine Anfrage, eine Antwort, UTF-8-JSON. Bedient von `nameplate rule` (stdin → stdout), vom
WebAssembly-Export `np_call` und von `nameplate_core::rule::answer`. Schlüssel und Codes sind englisch,
Anzeigetexte deutsch. Unbekannte Schlüssel werden abgelehnt; eine Anfrage ist
höchstens 64 KiB groß.

## Anfragen

```json
{ "op": "eichfrist", "row": "6.3", "start": { "marking": "M19" } }
```

`start` ist genau eines von `{"marking": "M19"}`, `{"verified": "2010-03-15"}`,
`{"placed_on_market": "2019-05-02"}` oder
`{"reverified": {"on": "2024-05-10", "previous_last_day": "2023-12-31", "unused_over_a_year": false}}`.
Statt `row` geht `"period": {"years": 6, "basis": "PTB-Zulassung …"}` (oder `months`).
Optional: `early_end` `{on, ground}`, `application` `{applied, checked}`,
`extensions`, eine Liste von `{tests_began, years, decided, lot}` in der Reihenfolge der Bescheide:
eine Folgeverlängerung verlängert das Ende, das die vorige hinterlassen hat.

```json
{ "op": "stichprobe", "device": "electricity-induction", "category": "4.1", "size": 4812,
  "years": [2011], "period_years": 16, "capacity_per_day": 60, "state": "NW" }
```

Optional: `prior_extension_years`, `last_day`, `plan` (`A`, `A2`, `B`), `extension`
(`"half"`, nur 4.3), `ptb_lot`, `as_of`.

```json
{ "op": "losnummer", "value": "E19 00057 03-01" }
{ "op": "anlage7" }
{ "op": "quellen" }
```

`anlage7` listet die Zeilen der Anlage 7, die nameplate führt. `quellen` listet jede Vorschrift,
die nameplate zitiert, mit ihrer Fundstelle und jedem Zitat im Wortlaut; der
[Regelwächter](@/docs/ai.de.md#der-regelwachter) prüft damit jede Woche, ob die Zitate noch
dort stehen:

```json
{ "contract": "nameplate.rule/1", "op": "quellen",
  "quellen": [ { "id": "de-messev-14", "title": "Mess- und Eichverordnung, § 14",
                 "url": "https://www.gesetze-im-internet.de/messev/__14.html", "sha256": null,
                 "citations": [ { "rule": "MessEV § 14 Abs. 1 Nr. 2, Abs. 4 Nr. 2",
                                  "quote": "den beiden letzten Ziffern der Jahreszahl …" } ] } ] }
```

Eine PDF-Quelle (die GM-VA SPV) trägt statt `null` die SHA-256 der Datei, die nameplate gelesen hat.

## Antworten

Jede Antwort trägt `"contract": "nameplate.rule/1"`, ihr `op`, das Ergebnis unter dem Namen des
`op` und eine `derivation`:

```json
{ "value": "2027-12-31",
  "summary": "Die Eichfrist endet am 31.12.2027.",
  "steps": [ { "text": "…", "rule": "MessEV § 34 Abs. 2 Satz 1", "quote": "…",
               "source": "de-messev-34", "inputs": { "arithmetic_end": "2027-12-31" },
               "result": "31.12.2027", "date": "2027-12-31", "inference": false } ],
  "rule_version": { "nameplate": "0.5.0", "metering": "0.36", "MessEG": "2024-10-23",
                  "MessEV": "2024-12-11", "GM-VA SPV": "2023-11-07" } }
```

`value` ist immer das Datum des letzten datierten Schritts.

## Ablehnungen

```json
{ "contract": "nameplate.rule/1",
  "refused": { "code": "marking-unreadable", "field": "start.marking", "message": "…" } }
```

`field` ist der Pfad in der Anfrage, `message` deutsch und für Menschen. Steuerzeichen aus der
Eingabe erscheinen maskiert und gekürzt.

| Code | Wann |
|---|---|
| `request-too-large` | über 64 KiB |
| `request-malformed` | kein JSON, kein UTF-8, unbekannter Schlüssel, falscher Typ |
| `date-invalid` | kein Datum `JJJJ-MM-TT` |
| `unknown-op` | `op` ist keines der fünf |
| `unknown-row` | keine Zeile der Anlage 7, die nameplate führt |
| `row-or-period` | beides oder keines von `row` und `period` |
| `marking-unreadable` | Kennzeichnung nicht lesbar |
| `marking-year-ambiguous` | Frist in Monaten (≥ 12, keine ganzen Jahre) mit Kennzeichnung: der Tag fehlt |
| `year-out-of-range` | ein Jahr außerhalb 1900–2200 |
| `period-zero` | eine Frist von null |
| `disuse-too-short` | Nichtgebrauch behauptet, aber nicht länger als ein Jahr |
| `ground-unknown` | Grund für das vorzeitige Ende nicht 1–5 |
| `extension-invalid` | null Jahre, oder Prüfbeginn nach dem verlängerten Ende |
| `calendar` | ein Datum verlässt den Kalender |
| `rule-disagreement` | nameplate und `metering` weichen ab (ein Fehler; nie erwartet) |
| `unknown-device`, `unknown-category`, `unknown-plan`, `unknown-state` | ein Code, der nicht in seiner Liste steht |
| `plan-not-allowed` | Plan A oder A2 in Kategorie 4.2 |
| `half-only-4-3` | `extension` außerhalb von 4.3 |
| `category-device` | Induktionszähler außerhalb 4.1, oder `ptb_lot` für ein anderes Gerät |
| `years-empty`, `years-too-many` | kein Jahr, oder mehr als 1.000 |
| `size-zero`, `capacity-zero` | Umfang oder Kapazität null |
| `lot-too-large` | mehr als 150.000 Geräte |
| `last-day-required` | frühere Verlängerungen ohne aktuelles Fristende |
| `losnummer-malformed` | nicht `X00 Z0000 00-00` |
| `internal` | die Antwort ließ sich nicht schreiben (ein Fehler; nie erwartet) |

## WebAssembly

Das Modul importiert nichts und exportiert drei Funktionen: `np_alloc(len)`,
`np_free(ptr, len)` und `np_call(ptr, len)`. Die Antwort kommt gepackt zurück, Zeiger in
den oberen 32 Bit, Länge in den unteren. Ein Beispiel ist `static/js/rechner.js` dieser Seite.
