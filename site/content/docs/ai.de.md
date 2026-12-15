+++
title = "KI-Vorschläge"
slug = "ki"
description = "KI-Vorschläge im Zählerregister: Frage als Abfrage, Profil für ERP-Exporte, Zeile der Anlage 7, Typenschild vom Foto. nameplate prüft, du übernimmst."
weight = 62

[extra]
group = "Verstehen"
+++

Ein Sprachmodell kann manches lesen, was eine Regel nicht lesen kann: eine Frage in deinen
Worten, die Spaltennamen eines fremden ERP-Exports, ein Foto vom Typenschild. Eine Frist
berechnen kann es nicht verlässlich. Deshalb nutzt nameplate ein Modell nur an den Rändern:

1. **Das Modell schlägt vor**, immer in einer festen Form (JSON Schema).
2. **nameplate prüft** den Vorschlag mit denselben Regeln, mit denen es alles andere prüft:
   den Parser der Abfragen, den Abgleich über die ganze Datei, die Zeilen der Anlage 7, die
   DIN-Nummer.
3. **Du übernimmst**, oder nicht. Kein Vorschlag schreibt etwas ins Register.

Die Frist, das Los, den Plan und die Befunde rechnet nameplate selbst, mit oder ohne Modell.
**Ohne Modell fehlt nichts außer den Vorschlägen**: der Desk zeigt dann keinen
KI-Knopf, die API antwortet `501`.

## Einrichten

```sh
export NAMEPLATE_MODEL=anthropic:claude-sonnet-5-5
export NAMEPLATE_MODEL_KEY_FILE=/run/secrets/anthropic
nameplated serve
```

`NAMEPLATE_MODEL` heißt `<anbieter>:<modell>`. Anbieter sind `anthropic`, `openai`, `gemini`
und `chat`. Ein Modell im eigenen Rechenzentrum, etwa unter Ollama oder vLLM, sprichst du
als `openai` an: beide bieten dieselbe Responses-API, und ohne Schlüssel genügt die Adresse.

```sh
export NAMEPLATE_MODEL=openai:qwen3.6:35b-a3b
export NAMEPLATE_MODEL_URL=http://127.0.0.1:11434
export NAMEPLATE_MODEL_EFFORT=none         # nicht erst nachdenken: schneller, und die Antwort kommt
export NAMEPLATE_MODEL_PROCESSOR=true      # das Modell läuft bei dir
```

`NAMEPLATE_MODEL_EFFORT` (`none`, `minimal`, `low`, `medium`, `high`) sagt einem Modell, das
vor der Antwort nachdenkt, wie viel. Ein Modell wie Qwen 3 denkt sonst bei jeder Frage lange
nach und füllt damit das Antwortbudget. `chat` ist für Server, die nur die
Chat-Completions-API kennen; dort lässt sich das Nachdenken nicht abschalten, und Fotos
gehen nicht hinüber.

Ein unbekannter Anbieter oder ein fehlender Schlüssel verhindert den Start. Den Schlüssel
schreibt nameplate in keine Antwort und kein Log. Alle Einstellungen stehen unter
[Betrieb](@/docs/operations.de.md#einstellungen).

Zum Ausprobieren ohne Anbieter und ohne Netz gibt es `reference:evals`: ein Ersatzmodell, das
mit den Referenzantworten der Eval-Sätze antwortet. `just serve-ai` startet den Desk
damit auf Port 8081.

## Fragen

Statt einer [Abfrage](@/docs/queries.de.md) schreibst du eine Frage und drückst **✦ Fragen**.
Das Modell schreibt die Abfrage, der Parser liest sie. Liest er sie nicht, bekommt das Modell
seine Ablehnung und einen zweiten Versuch. Was dann in der Abfragezeile steht, ist eine
gewöhnliche Abfrage: du siehst sie als Bedingungen, änderst sie und teilst ihren Link.

{{ <shot name="ai-question" alt="Die Frage „Gaszähler, deren Frist 2027 endet“ als Abfrage sparte:gas frist:2027, mit KI-Hinweis und den gefundenen Geräten" /> }}

Lehnt nameplate eine Abfrage ab, die du selbst geschrieben hast, bietet der Desk an,
sie als Frage zu stellen.

## Profil vorschlagen

Ein Export, den kein Profil liest, wird beim [Abgleich](@/docs/erp-import.de.md#mit-einem-modell)
fast ganz abgewiesen. **✦ Profil vorschlagen** lässt das Modell ein Profil schreiben, die
Codetabellen eingeschlossen. nameplate liest dann die ganze Datei mit beiden Profilen und
urteilt: liest besser, gleich, schlechter oder gar nicht. Schlechter heißt: eine Zeile, die das
alte Profil liest, liest das neue anders oder gar nicht. Das Profil lädst du herunter und legst
es zu deinen Profilen. Übernommen wird erst, was du dann mit ihm in der Vorschau liest.

## Zeile der Anlage 7

Ein Gerät, dessen Bauart keine Zeile der Anlage 7 hat, bekommt keine Frist. Auf seiner Seite
schlägt **✦ Zeile vorschlagen** eine vor, mit Begründung, oder erklärt die Bauart für nicht
eichpflichtig, oder stellt eine Rückfrage, wenn Bezeichnung und Hersteller nicht reichen.

nameplate prüft: Die Zeile muss eine der Anlage 7 sein, und ihre Sparte muss zu den
DIN-Nummern der Geräte dieser Bauart passen. Eine Wasserzähler-Zeile für Geräte mit
DIN-Nummer `7ELS…` (Gas) ist ein Widerspruch, und ein Gerät mit DIN-Nummer ist nie
eichpflichtfrei. Was du übernimmst, wird eine [Korrektur](@/docs/register.de.md#korrekturen-statt-uberschreiben) des
Bauart-Fakts.

**Nicht nur Zähler.** Auf dem Platz eines Zählers stehen oft weitere Geräte. Das
Smart-Meter-Gateway und sein Kommunikationsadapter sind eichrechtlich erfasst, Anlage 7
Nr. 6.8, aber nicht befristet. Steuerboxen, CLS-Module und Router sind keine Messgeräte: das
Modell schlägt für sie „nicht eichpflichtig“ vor. Beide stehen ohne Frist im Register, mit
Platz, Gebäude und Lebenslauf.

## Typenschild prüfen

Auf der Seite eines Geräts lädst du ein Foto seines Typenschilds hoch. Das Modell liest
Hersteller, Typ, Seriennummer, Kennzeichnung, Zulassung und DIN-Nummer; was es nicht sicher
liest, lässt es leer. nameplate vergleicht jedes Feld mit dem Register: **gleich**,
**weicht ab**, **nicht gelesen** oder **widersprüchlich** (die DIN-Nummer nennt einen anderen
Hersteller als das Schild). Weicht die Kennzeichnung ab, steht daneben, welches Fristende jede
der beiden ergäbe.

{{ <shot name="ai-plate" alt="Ein Typenschild gegen das Register: Kennzeichnung M22 auf dem Schild, M24 im Register, Fristende 31.12.2030 statt 31.12.2032" /> }}

Eine abweichende Kennzeichnung oder Seriennummer übernimmst du mit deinem Kürzel. Sie wird eine
Korrektur des Geräte-Fakts und gilt ab dem Tag, den der korrigierte Fakt hatte.

## Was das Modell sieht

Ein Modell sieht nur, was seine Aufgabe braucht. Auf dem Typenschild steht keine Person, in
einem ERP-Export oft schon.

| Vorschlag | Das Modell sieht | Nur als Auftragsverarbeiter |
|---|---|---|
| Fragen | die Frage, die Grammatik der Abfragen, das heutige Datum | – |
| Profil | Kopfzeile, Wertformen jeder Spalte (`99.99.9999`), die Werte der Spalten zur Geräteart, die Abweisungen | die ersten 20 Zeilen, alle abgewiesenen Werte |
| Zeile | Bezeichnung, Hersteller, Zulassung der Bauart, die DIN-Nummern ihrer Geräte, die Zeilen der Anlage 7 | – |
| Typenschild | – | das Foto |

Auftragsverarbeiter ist ein Modell, das bei dir läuft oder für das du einen Vertrag zur
Auftragsverarbeitung hast. Erklärst du es mit `NAMEPLATE_MODEL_PROCESSOR=true`, sieht es Zeilen
und Fotos. Ohne die Erklärung bietet der Desk die Prüfung des Typenschilds nicht an, und
die API antwortet `403 processor-required`.

## Gekennzeichnet

Was ein Modell geschrieben hat, steht im Desk in Violett, mit „✦ KI-Vorschlag“, dem
Namen des Modells und dem Hinweis nach Art. 50 der KI-Verordnung: „KI-generiert: Vorschlag
eines Sprachmodells (Art. 50 KI-Verordnung). Prüfe ihn, bevor du ihn übernimmst.“ Die API
trägt dasselbe als `generated: {model, disclosure}`. Ein übernommener Vorschlag nennt im
Lebenslauf seine Herkunft: `ai:nameplate:claude-sonnet-5-5:mk` heißt Typenschild, Modell,
dein Kürzel.

## Messen, bevor du vertraust

Ob ein Modell gut genug ist, misst `nameplated eval` an vier Sätzen in `evals/`, mit
denselben Prüfungen wie die API:

| Satz | Fälle | gezählt wird | Schwelle |
|---|---|---|---|
| `questions` | 200 Fragen | dieselbe Abfrage wie die Referenz | 90 % |
| `bauarten` | 500 Bauarten, Gateways, Steuerboxen und CLS-Module eingeschlossen | dieselbe Zeile, Ausnahme oder Rückfrage | 95 % |
| `dialects` | 5 Exporte (Excel, ANSI mit Tabulator, englisch, Pipe, Materialstamm) | jede Zeile gleich gelesen wie mit dem Referenzprofil, keine abgewiesen | 99 % |
| `nameplates` | 300 gerenderte Schilder | jedes Feld, das schwächste zählt | 95 % |

```console
$ NAMEPLATE_MODEL=openai:qwen3:8b NAMEPLATE_MODEL_URL=http://127.0.0.1:11434 \
  NAMEPLATE_MODEL_EFFORT=none nameplated eval questions,bauarten --report result.json
```

Unter der Schwelle endet `eval` mit Code 1 und nennt jeden Fehlgriff. Die Sätze sind erzeugt,
nicht gesammelt: keine Person, kein echtes Gerät. `node evals/make.mjs --plates` erzeugt sie
neu, mit festem Startwert, also Byte für Byte gleich. Die CI misst jeden Satz mit dem
Ersatzmodell `reference:evals`, das 100 % erreichen muss; `--perturbed` gibt jedem Fall die
Antwort des nächsten und muss durchfallen. So ist sicher, dass die Messung misst.

### Gemessen

| Modell | Datum | Rechner | `questions` | `bauarten` | `dialects` | `nameplates` |
|---|---|---|---|---|---|---|
| `reference:evals` (Ersatzmodell) | jeder CI-Lauf | – | 100 % | 100 % | 100 % | 100 % |
| `openai:qwen3.6:35b-a3b` über Ollama, Effort `none` | 15.12.2026 | Apple M4 Pro, 48 GiB | 36,0 % ✗ | 55,4 % ✗ | 0,0 % ✗ | 59,3 % ✗ |
| `openai:qwen3:8b` über Ollama, Effort `none` | 15.12.2026 | Apple M4 Pro, 48 GiB | 30,0 % ✗ | 33,0 % ✗ | 0,0 % ✗ | 0,0 % ✗ |

Lokale Modelle ohne Nachdenken bestehen keine Schwelle. Sie schreiben Herstellerkürzel, die es
nicht gibt (`hersteller:LAG`, wo das FLAG von Landis+Gyr `LGZ` ist), verwechseln `befund:` mit
`status:` und lassen die `zeile:` weg, die eine Zeile der Anlage 7 braucht. Bei `dialects` lässt
das 35B-Modell Spalten unzugeordnet oder erfindet Schlüssel; das 8B-Modell liest drei Exporte
falsch und läuft bei zweien in die Zeitgrenze. Das 8B-Modell kann nicht sehen, also lehnt es
jedes Typenschild ab; das 35B-Modell liest Seriennummer und Bezeichnung gut, Zulassungsnummer
und FLAG schlecht. Ohne feste Temperatur schwankt `questions` zwischen Läufen um ein paar Punkte.
Genau das fangen die Schwellen ab: miss ein Modell, bevor du es für dein Team einschaltest. Die
Berichte liegen in
[`evals/results/`](https://github.com/hupe1980/nameplate/tree/main/evals/results), mit jedem
Fehlgriff und Feld; der Site-Build prüft, dass diese Tabelle zu ihnen passt.

## Der Regelwächter

Eine Frist ist nur so gut wie der Wortlaut, auf den sie sich beruft. Jeder Schritt einer
[Herleitung](@/docs/derivation.de.md) zitiert seine Vorschrift wörtlich, und jedes Zitat nennt
seine Quelle. `nameplate quellen` listet sie:

```console
$ nameplate quellen
Mess- und Eichverordnung, § 34 · 9 Zitate
  https://www.gesetze-im-internet.de/messev/__34.html
Mess- und Eichverordnung, Anlage 7 · 32 Zitate
  https://www.gesetze-im-internet.de/messev/anlage_7.html
…
GM-VA SPV, Stand 07.11.2023 (Vollzugsbehörden, über die DAM) · 17 Zitate · PDF, per Prüfsumme
```

Jeden Montag holt der Regelwächter (`scripts/rule-watch.mjs`) jede Quelle und sucht jedes
Zitat im Text, Leerzeichen und Silbentrennung ausgeglichen. Die GM-VA SPV ist ein PDF; dort
vergleicht er die Prüfsumme der Datei. Hat sich ein Zitat bewegt, öffnet er ein Issue mit der
Liste. Der Regelwächter braucht kein Modell: er vergleicht nur Text.

```sh
nameplate quellen --json | node scripts/rule-watch.mjs
```

Exit-Code `0`: alle Zitate stehen, `1`: eines hat sich bewegt, `2`: eine Quelle war nicht
erreichbar.

## Grenzen

- Höchstens vier Vorschläge gleichzeitig (`503 model-busy`), jeder höchstens 60 Sekunden
  (`504 model-timeout`).
- Eine Frage hat höchstens 500 Zeichen, ein Foto höchstens 8 MiB (JPEG, PNG, WebP).
- [MCP](@/docs/mcp.de.md) schlägt nichts vor: ein Assistent liest dort das Register und hat sein
  eigenes Modell.
- Die API für alle Vorschläge steht unter [API](@/docs/api.de.md#ki-vorschlage).
