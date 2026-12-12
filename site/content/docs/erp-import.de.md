+++
title = "Abgleich"
slug = "abgleich"
description = "Den Zählerbestand aus dem ERP übernehmen (CSV, SAP IS-U): Profil, Vorschau ohne Schreiben, Übernahme als ein Änderungssatz. Wiederholt ändert sie nichts."
weight = 65

[extra]
group = "Anbinden"
+++

Dein Bestand steht heute in einem ERP, etwa SAP IS-U. Der Abgleich liest dessen Export gegen
das Register und zeigt, was sich ändern würde: neue Geräte, geänderte, umgezogene,
ausgebaute, unveränderte und abgewiesene. Erst wenn du übernimmst, wird daraus ein
Änderungssatz aus [Fakten](@/docs/register.de.md). Jeder Fakt nennt den Import als Quelle.

Lies den Export so oft du willst. **Dieselbe Datei zweimal ergibt beim zweiten Mal null
Fakten**, und an die übrigen Geräte des Registers rührt der Abgleich nicht: Fehlt ein Gerät
in der Datei, heißt das nicht, dass es ausgebaut ist.

{{ <shot name="import" alt="Vorschau eines Exports: neu, geändert, umgezogen, ausgebaut, unverändert, abgewiesen, und die Abweisungen nach Grund" /> }}

## In fünf Schritten

1. Im [Schreibtisch](@/docs/desk.de.md) auf **Abgleich**, das Profil wählen
   (`standard` oder `sap-isu`), die CSV-Datei hineinziehen.
2. Die Vorschau lesen: die Zahlen je Klasse, die neuen Bauarten, die abgewiesenen Zeilen
   nach Grund, die Änderungen Feld für Feld.
3. Was abgewiesen ist, im ERP oder im Profil korrigieren und die Datei neu lesen.
4. Dein Kürzel eintragen, **Übernehmen**.
5. Nächsten Monat denselben Export wieder lesen: Die Vorschau zeigt nur, was sich seitdem
   geändert hat.

Auf der Kommandozeile geht dasselbe:

```console
$ nameplated import zaehlerliste.csv
Abgleich mit Profil standard (nameplate: die veröffentlichte Spaltenliste): 11 Zeilen
  4 neu · 0 geändert · 0 umgezogen · 0 ausgebaut · 0 unverändert · 7 abgewiesen
  53.568 Geräte im Register stehen nicht in der Datei; sie bleiben, wie sie sind.
  neue Bauart: LGZ E350 · Anlage 7 6.3

Abgewiesen, nach Grund:
  1× flag-malformed in flag: „XX“ ist kein FLAG-Kürzel: erwartet sind drei Buchstaben wie EMH. (Zeile 7)
  1× number-twice in number „Z-1“: Diese Gerätenummer steht schon in Zeile 2. (Zeile 8)
  1× date-invalid in installed: „31.02.2024“ ist kein Datum (YYYY-MM-DD oder DD.MM.YYYY). (Zeile 9)
  …

Eichfrist laut ERP: 0 von 2 weichen ab (verglichen, nicht übernommen).

Vorschau: nichts wurde geschrieben (11 Fakten bei Übernahme). Übernehmen mit --commit --by <kürzel>.

$ nameplated import zaehlerliste.csv --commit --by mk
```

Mit `--profile sap-isu` liest derselbe Befehl einen Export aus SAP, mit `--json` antwortet er
als JSON. Exit-Code 0: alles lesbar, 1: Zeilen abgewiesen, 2: Datei oder Profil nicht
lesbar, 3: das Register antwortet nicht.

## Die Spaltenliste

Das Profil `standard` liest nameplates eigene Spaltenliste: eine Zeile je Gerät, mit seiner
Bauart und seinem aktuellen Einbau. Getrennt durch Semikolon, UTF-8, Datumsangaben als
`2024-03-01` oder `01.03.2024`. Die Kopfzeile nennt die Spalten; ihre Reihenfolge ist egal.

| Spalte | Bedeutung | Beispiel | Pflicht |
|---|---|---|---|
| `flag` | Hersteller als FLAG-Kürzel (DIN 43863-5) | `EMH` | ja |
| `designation` | Typ | `eHZ` | ja |
| `serial` | Seriennummer des Herstellers | `10005308` | ja |
| `number` | deine Gerätenummer, eindeutig im Bestand | `E-0005308` | ja |
| `row` | Zeile der Anlage 7 (`nameplate anlage7`) | `6.3` | für eine neue Bauart |
| `approval` | Zulassung, unterscheidet Bauarten gleichen Typs | `DE-08-MI003-PTB012` | |
| `din` | Identifikationsnummer nach DIN 43863-5 | `1EMH0010005308` | |
| `marking` | Kennzeichnung vom Typenschild | `M19`, `DE-M19`, `2019` | |
| `verified` | geeicht am | `2019-05-02` | |
| `placed_on_market` | nachweislich in Verkehr gebracht am | `02.05.2019` | |
| `received` | erhalten am (sonst: der Einbautag oder heute) | `2019-06-01` | |
| `place` | MeLo-ID oder ein eigener Platzschlüssel | `DE00056266802AO6G56M11SN51G21M24S`, `GP-000123` | |
| `building` | Gebäudeschlüssel, etwa das Anschlussobjekt; nie eine Adresse | `HAUS-004711` | |
| `role` | `meter`, `gateway`, `transformer`, `auxiliary` oder `control` | `meter` (Vorgabe) | |
| `installed` | eingebaut am | `2024-03-01` | mit `place` |
| `removed` | ausgebaut am | `2026-10-15` | |
| `eichfrist` | Eichfrist laut ERP, ein Tag oder ein Jahr: verglichen, nie übernommen | `31.12.2027`, `2027` | |

Was die Zellen sagen:

- **Eine leere Zelle sagt nichts** über ihr Feld. Sie löscht nichts, was das Register weiß.
- **Ein leerer Platz heißt „nicht eingebaut“**, sobald die Spalte `place` in der Datei steht.
  Ist das Gerät im Register eingebaut, braucht sein Ausbau ein Datum in `removed`; ohne Datum
  weist nameplate die Zeile ab (`removal-unknown`), statt einen Ausbautag zu erfinden.
- **Eine Bauart ändert der Abgleich nie.** Nennt die Datei für eine bekannte Bauart eine
  andere Zeile der Anlage 7, zeigt die Vorschau das als Abweichung; die Bauart bleibt.
- **Jede andere Spalte bleibt außen vor.** Kundennamen, Adressen, Tarife: Was das Profil nicht
  liest, wird weder gelesen noch gespeichert, auch nicht in der Vorschau.

`nameplated seed --export musterstadt.csv` schreibt Stadtwerke Musterstadt als solche Datei:
ein Beispiel mit 53.566 Zeilen zum Ausprobieren.

## Profile

Ein Profil sagt, wie eine Datei zu lesen ist: Trennzeichen, Zeichensatz, Datumsformate, welche
Spalte welches Feld ist, und Codetabellen für Werte, die das ERP anders schreibt. Eingebaut
sind zwei:

- **`standard`** liest die Spaltenliste oben.
- **`sap-isu`** liest den Geräteexport aus SAP IS-U (View `V_EGER`, unter den technischen
  Feldnamen, als Download aus SE16 oder SQVI): Windows-1252, `20240301` und `01.03.2024`,
  `00000000` und `31.12.9999` als leer, `EQUNR` ohne führende Nullen und zugleich als
  externe Id `sap/equipment`.

Ein eigenes Profil ist eine TOML-Datei:

```toml
profile = "nameplate.profile/1"
name = "stadtwerke"
title = "Stadtwerke: Zählerliste aus dem ERP"

[file]
delimiter = ";"
encoding = "windows-1252"          # oder "utf-8"
dates = ["DD.MM.YYYY"]             # auch "YYYY-MM-DD", "YYYYMMDD"
empty = ["00000000"]               # Werte, die „leer“ bedeuten

[fields]
number = { column = "Zählernummer", trim_zeros = true }
serial = "Seriennummer"
flag = { column = "Hersteller", codes = "hersteller" }
designation = "Typ"
row = { column = "Material", codes = "anlage7" }
marking = "Eichjahr"
place = { column = "MeLo", optional = true }
installed = "Einbaudatum"
role = { value = "meter" }         # ein fester Wert für jede Zeile

[[external]]                       # eine Id eines anderen Systems
owner = "erp"
kind = "zaehler"
column = "Zählernummer"

[codes.hersteller]                 # Wert der Datei → Wert für nameplate
"EMH metering" = "EMH"
"Landis+Gyr" = "LGZ"

[codes.anlage7]
"4711" = "6.3"
```

Ein Wert, der in einer Codetabelle fehlt, wird mit Spalte und Wert abgewiesen. Die Vorschau
gruppiert diese Fälle, damit du siehst, welche Einträge noch fehlen. Eine Spalte mit
`optional = true` darf in der Datei fehlen.

Lege eigene Profile in ein Verzeichnis und nenne es dem Dienst mit `NAMEPLATE_PROFILE_DIR`.
Er liest sie beim Start; ein ungültiges Profil verhindert den Start und nennt den Grund.
Über HTTP wählst du ein Profil nur mit seinem Namen, nie mit einem Pfad. Auf der
Kommandozeile geht auch der Pfad einer `.toml`-Datei.

Kein Profil zur Hand? `nameplate profile` schlägt eins vor:

```console
$ nameplate profile zaehlerliste.csv > stadtwerke.toml

· Codetabelle [codes.hersteller] ausfüllen: jeder Wert ohne Eintrag wird abgewiesen
· Nicht gelesen (bleibt außen vor): Kunde, Straße

Speichern, prüfen, dann: nameplate import <datei> --profile <profil.toml>
```

Der Vorschlag erkennt deutsche Spaltennamen, die technischen Namen aus SAP, Trennzeichen,
Zeichensatz und Datumsformate. Die Codetabellen legt er mit den gefundenen Werten an,
auskommentiert zum Ausfüllen.

### Mit einem Modell

Den Vorschlag von `nameplate profile` füllst du von Hand: die Codetabellen, und was es nicht
erkennt. Mit einem [Modell](@/docs/ai.de.md) füllt das Modell sie aus, und nameplate prüft das
Ergebnis. Wirft die Vorschau viele Zeilen ab, bietet der Schreibtisch **✦ Profil vorschlagen**
an; auf der Kommandozeile heißt es `nameplated propose profile`.

nameplate liest dann **die ganze Datei mit beiden Profilen**: wie viele Zeilen das alte und
das neue abweisen, und ob jede Zeile, die das alte liest, beim neuen dasselbe ergibt. Liest
das neue Profil auch nur eine Zeile anders, heißt das Urteil „Liest schlechter“, mit den
ersten 20 Zeilen. Das Profil lädst du herunter, prüfst es und legst es zu deinen Profilen.
Übernommen wird nichts, bevor du mit dem Profil die Vorschau liest.

Das Modell sieht die Kopfzeile, die Form der Werte jeder Spalte (`99.99.9999`, `AAA`), die
Werte der Spalten, die eine Geräteart beschreiben (Hersteller, Typ, Zulassung, Zeile,
Kennzeichnung), und die Abweisungen des alten Profils. Einen Namen, eine Anschrift oder eine
ganze Zeile sieht es nur, wenn du es als Auftragsverarbeiter erklärt hast: dann die ersten 20
Zeilen.

## Offline prüfen

`nameplate import` braucht kein Register. Es zeigt, was das Profil aus der Datei liest und
was es abweist, mit denselben Codes wie die Vorschau:

```console
$ nameplate import zaehlerliste.csv --profile stadtwerke.toml
Profil stadtwerke (Stadtwerke: Zählerliste aus dem ERP): 11 Zeilen
  4 lesbar · 7 abgewiesen
…
```

Ob Gerätenummern, Plätze und Bauarten zum Register passen, sagt erst die Vorschau.
Exit-Code 0: alle Zeilen lesbar, 1: Zeilen abgewiesen, 2: Datei oder Profil nicht lesbar.

## Die Vorschau

Die Vorschau rechnet gegen einen festen Stand des Registers und schreibt nichts. Jede Zeile
gehört zu genau einer Klasse:

| Klasse | Heißt | Wird bei Übernahme |
|---|---|---|
| neu | Hersteller und Seriennummer kennt das Register nicht | Erhalt, Einbau, Ausbau |
| geändert | ein Feld weicht ab | eine Korrektur, die den alten Fakt nennt |
| umgezogen | ein anderer Platz | Ausbau am alten, Einbau am neuen Platz |
| ausgebaut | ein Ausbaudatum | Ausbau an diesem Tag |
| unverändert | das Register weiß das schon | nichts |
| abgewiesen | die Zeile ist nicht übernehmbar | nichts |

Dazu nennt sie die neuen Bauarten, die Geräte des Registers, die in der Datei fehlen, und ob
dieselbe Datei schon einmal übernommen wurde, wann und von wem.

## Die Übernahme

Die Übernahme erfasst, was die Vorschau gezeigt hat, als einen Änderungssatz oder gar nicht.
Abgewiesene Zeilen bleiben draußen. Wurde seit der Vorschau etwas erfasst, lehnt nameplate
die Übernahme ab (`register-changed`): Lade die Vorschau neu und prüfe sie noch einmal.

Jeder Fakt trägt die Quelle `import:<id>`. Der Import selbst wird mit der Prüfsumme der Datei
und des Profils, der Zahl der Zeilen und Fakten und deinem Kürzel gespeichert. So lässt sich
jede Änderung auf die Datei zurückführen, aus der sie kam. Den Inhalt der Datei speichert
nameplate nicht.

## Eichfrist laut ERP

Führt dein ERP eine eigene Eichfrist, gib sie in der Spalte `eichfrist` mit. nameplate
vergleicht sie mit der Frist, die es selbst aus den Fakten herleitet. Zur Frist wird sie nie.
Die Vorschau zählt die Abweichungen und zeigt für jede, wie nameplate rechnet. Eine
Abweichung ist ein Hinweis, kein Fehler: Oft fehlt dem ERP eine Nacheichung oder die
Verlängerung eines Stichprobenloses.

Mit der Übernahme merkt sich nameplate die letzte Angabe des ERP je Gerät, als Angabe, mit dem
Tag des Abgleichs. Weicht sie ab, ist das der [Befund](@/docs/findings.de.md) `erp`, bis ein späterer
Abgleich eine passende Frist bringt. Eine leere Spalte ändert daran nichts: was das ERP nicht
sagt, widerruft nichts. Die Frist des Geräts bleibt, wie nameplate sie herleitet.

## Abweisungen

Jede abgewiesene Zeile nennt Zeile, Spalte, Wert und einen stabilen Code. Die häufigsten:

| Code | Heißt |
|---|---|
| `value-missing` | ein Pflichtfeld ist leer |
| `code-unknown` | der Wert steht nicht in der Codetabelle des Profils |
| `date-invalid` | kein Datum in einem der Formate des Profils |
| `flag-malformed`, `marking-unreadable`, `building-malformed` | Hersteller, Kennzeichnung oder Gebäudeschlüssel nicht lesbar |
| `number-twice`, `identification-twice`, `slot-twice`, `row-duplicate` | in der Datei doppelt |
| `bauart-inconsistent` | dieselbe Bauart mit verschiedenen Zeilen der Anlage 7 |
| `row-missing` | eine unbekannte Bauart ohne Zeile der Anlage 7 |
| `installed-missing`, `removed-before-installed` | Einbau fehlt oder liegt nach dem Ausbau |
| `number-taken`, `identification-taken`, `slot-taken` | im Register schon vergeben |
| `place-differs`, `removal-unknown`, `device-retired` | passt nicht zur Geschichte des Geräts |

Die ganze Datei weist nameplate ab bei `file-too-large` (über 64 MiB), `rows-too-many` (über
1.000.000 Zeilen), `encoding-invalid`, `header-missing`, `column-missing`,
`column-ambiguous` und `profile-unknown`.

## Über HTTP

| Aufruf | Antwort |
|---|---|
| `GET /api/v1/profiles` | die Profile mit ihren Spalten |
| `POST /api/v1/imports/preview?profile=sap-isu` | die Vorschau (`nameplate.import/1`) |
| `POST /api/v1/imports?profile=sap-isu&basis=…&by=mk` | 201 mit `import`, 409 `register-changed` |

Der Text der Anfrage ist die Datei, wie das ERP sie schreibt, als `text/csv`. Wie beim
Erfassen von Fakten gilt: nur über diese Maschine (`host-refused`), nur `text/csv`
(`media-type-unsupported`), höchstens 64 MiB (`request-too-large`). Gib als `basis` den Wert
aus der Vorschau zurück. Alles Weitere steht in der [API](@/docs/api.de.md).

```sh
curl -s -X POST 'http://127.0.0.1:8080/api/v1/imports/preview?profile=sap-isu' \
  -H 'Content-Type: text/csv' --data-binary @bestand.csv
```

## Grenzen

Eine Zeile beschreibt den aktuellen Einbau eines Geräts, keine ganze Einbaugeschichte. Ein
Gerät, das zwischen zwei Exporten zweimal umgezogen ist, erscheint mit seinem letzten Platz.
Nacheichungen, Stichprobenlose und Verlängerungen kommen als
[Fakten](@/docs/api.de.md) ins Register, nicht über die Spaltenliste. Eine Bauart, die schon im
Register steht, ändert der Abgleich nicht; korrigiere sie mit einem Fakt.
