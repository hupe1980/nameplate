+++
title = "ERP import"
description = "Take over your meter inventory from the ERP (CSV, SAP IS-U): profile, preview without writing, commit as one change set. Repeating it changes nothing."
weight = 65

[extra]
group = "Integrate"
+++

Your inventory lives in an ERP today, such as SAP IS-U. The *Abgleich* (import and
reconciliation) reads its export against the register and shows what would change: new
devices, changed, moved, removed, unchanged and rejected ones. Only when you commit does it
become a change set of [facts](@/docs/register.md). Every fact names the import as its
source.

Read the export as often as you like. **The same file twice yields zero facts the second
time**, and the import leaves the register's other devices alone: a device missing from the
file does not mean it was removed.

{{ <shot name="import" alt="Preview of an export: new, changed, moved, removed, unchanged, rejected, and the rejections by reason" /> }}

## In five steps
The desk speaks German; labels are given as they appear.

1. In the [desk](@/docs/desk.md), open **Abgleich**, choose the profile
   (`standard` or `sap-isu`) and drop in the CSV file.
2. Read the preview: the counts per class, the new *Bauarten* (device types), the rejected
   rows by reason, the changes field by field.
3. Fix what was rejected, in the ERP or in the profile, and read the file again.
4. Enter your initials and click **Übernehmen** (commit).
5. Next month, read the same export again: the preview shows only what has changed since.

The same works on the command line:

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

With `--profile sap-isu` the same command reads an export from SAP; with `--json` it answers
in JSON. Exit code 0: everything readable, 1: rows rejected, 2: file or profile unreadable,
3: the register does not answer.

## The column list
The `standard` profile reads nameplate's own column list: one row per device, with its Bauart
and its current installation. Semicolon-separated, UTF-8, dates as `2024-03-01` or
`01.03.2024`. The header row names the columns; their order does not matter.

| Column | Meaning | Example | Required |
|---|---|---|---|
| `flag` | manufacturer as FLAG code ([DIN 43863-5](@/docs/glossary.md#din-43863-5)) | `EMH` | yes |
| `designation` | type | `eHZ` | yes |
| `serial` | manufacturer's serial number | `10005308` | yes |
| `number` | your device number, unique in the inventory | `E-0005308` | yes |
| `row` | row of Anlage 7 (`nameplate anlage7`) | `6.3` | for a new Bauart |
| `approval` | approval, distinguishes Bauarten of the same type | `DE-08-MI003-PTB012` | |
| `din` | identification number per DIN 43863-5 | `1EMH0010005308` | |
| `marking` | *Kennzeichnung* from the nameplate | `M19`, `DE-M19`, `2019` | |
| `verified` | verified on | `2019-05-02` | |
| `placed_on_market` | demonstrably placed on the market on | `02.05.2019` | |
| `received` | received on (otherwise: the installation day or today) | `2019-06-01` | |
| `place` | MeLo ID or a location key of your own | `DE00056266802AO6G56M11SN51G21M24S`, `GP-000123` | |
| `building` | building key, such as the connection object; never an address | `HAUS-004711` | |
| `role` | `meter`, `gateway`, `transformer`, `auxiliary` or `control` | `meter` (default) | |
| `installed` | installed on | `2024-03-01` | with `place` |
| `removed` | removed on | `2026-10-15` | |
| `eichfrist` | Eichfrist according to the ERP, a day or a year: compared, never taken over | `31.12.2027`, `2027` | |

What the cells say:

- **An empty cell says nothing** about its field. It deletes nothing the register knows.
- **An empty place means "not installed"** once the `place` column is in the file. If the
  device is installed in the register, its removal needs a date in `removed`; without one,
  nameplate rejects the row (`removal-unknown`) instead of inventing a removal day.
- **The import never changes a Bauart.** If the file names a different Anlage 7 row for a
  known Bauart, the preview shows it as a discrepancy; the Bauart stays.
- **Every other column stays out.** Customer names, addresses, tariffs: what the profile does
  not read is neither read nor stored, not even in the preview.

`nameplated seed --export musterstadt.csv` writes Stadtwerke Musterstadt as such a file: a
sample of 53,566 rows to try things out.

## Profiles
A profile says how to read a file: delimiter, character set, date formats, which column is
which field, and code tables for values the ERP writes differently. Two are built in:

- **`standard`** reads the column list above.
- **`sap-isu`** reads the device export from SAP IS-U (view `V_EGER`, under the technical
  field names, downloaded from SE16 or SQVI): Windows-1252, `20240301` and `01.03.2024`,
  `00000000` and `31.12.9999` as empty, `EQUNR` without leading zeros and also as the external
  id `sap/equipment`.

A profile of your own is a TOML file:

```toml
profile = "nameplate.profile/1"
name = "stadtwerke"
title = "Stadtwerke: Zählerliste aus dem ERP"

[file]
delimiter = ";"
encoding = "windows-1252"          # or "utf-8"
dates = ["DD.MM.YYYY"]             # also "YYYY-MM-DD", "YYYYMMDD"
empty = ["00000000"]               # values that mean "empty"

[fields]
number = { column = "Zählernummer", trim_zeros = true }
serial = "Seriennummer"
flag = { column = "Hersteller", codes = "hersteller" }
designation = "Typ"
row = { column = "Material", codes = "anlage7" }
marking = "Eichjahr"
place = { column = "MeLo", optional = true }
installed = "Einbaudatum"
role = { value = "meter" }         # a fixed value for every row

[[external]]                       # an id from another system
owner = "erp"
kind = "zaehler"
column = "Zählernummer"

[codes.hersteller]                 # value in the file → value for nameplate
"EMH metering" = "EMH"
"Landis+Gyr" = "LGZ"

[codes.anlage7]
"4711" = "6.3"
```

A value missing from a code table is rejected with its column and value. The preview groups
these cases so you see which entries are still missing. A column with `optional = true` may
be absent from the file.

Put your own profiles in a directory and point the service at it with
`NAMEPLATE_PROFILE_DIR`. It reads them at startup; an invalid profile stops the start and
names the reason. Over HTTP you choose a profile only by its name, never by a path. On the
command line the path of a `.toml` file works too.

No profile at hand? `nameplate profile` suggests one:

```console
$ nameplate profile zaehlerliste.csv > stadtwerke.toml

· Codetabelle [codes.hersteller] ausfüllen: jeder Wert ohne Eintrag wird abgewiesen
· Nicht gelesen (bleibt außen vor): Kunde, Straße

Speichern, prüfen, dann: nameplate import <datei> --profile <profil.toml>
```

The suggestion recognises German column names, SAP's technical names, delimiters, character
sets and date formats. It creates the code tables with the values it found, commented out for
you to fill in.

### With a model
You fill in the suggestion from `nameplate profile` by hand: the code tables, and whatever it
did not recognise. With a [model](@/docs/ai.md), the model fills them in and nameplate
checks the result. When the preview rejects many rows, the desk offers **✦ Profil
vorschlagen** (suggest profile); on the command line it is `nameplated propose profile`.

nameplate then reads **the whole file with both profiles**: how many rows the old and the new
one reject, and whether every row the old one reads yields the same with the new one. If the
new profile reads even one row differently, the verdict is "Liest schlechter" (reads worse),
with the first 20 rows. You download the profile, check it and add it to your profiles.
Nothing is committed until you read the preview with that profile.

The model sees the header row, the shape of each column's values (`99.99.9999`, `AAA`), the
values of the columns that describe a device type (manufacturer, type, approval, row,
marking), and the old profile's rejections. It sees a name, an address or a whole row only if
you have declared it a data processor: then the first 20 rows.

## Checking offline
`nameplate import` needs no register. It shows what the profile reads from the file and what
it rejects, with the same codes as the preview:

```console
$ nameplate import zaehlerliste.csv --profile stadtwerke.toml
Profil stadtwerke (Stadtwerke: Zählerliste aus dem ERP): 11 Zeilen
  4 lesbar · 7 abgewiesen
…
```

Whether device numbers, places and Bauarten fit the register is something only the preview
tells you. Exit code 0: all rows readable, 1: rows rejected, 2: file or profile unreadable.

## The preview
The preview computes against a fixed state of the register and writes nothing. Every row
belongs to exactly one class:

| Class | Means | On commit becomes |
|---|---|---|
| neu (new) | the register does not know the manufacturer and serial number | receipt, installation, removal |
| geändert (changed) | a field differs | a correction that names the old fact |
| umgezogen (moved) | a different place | removal at the old, installation at the new place |
| ausgebaut (removed) | a removal date | removal on that day |
| unverändert (unchanged) | the register already knows this | nothing |
| abgewiesen (rejected) | the row cannot be taken over | nothing |

It also names the new Bauarten, the register's devices missing from the file, and whether the
same file was committed before, when and by whom.

## Committing
The commit records what the preview showed, as one change set or not at all. Rejected rows
stay out. If anything was recorded since the preview, nameplate refuses the commit
(`register-changed`): reload the preview and check it again.

Every fact carries the source `import:<id>`. The import itself is stored with the checksum of
the file and the profile, the number of rows and facts, and your initials. So every change can
be traced back to the file it came from. nameplate does not store the file's content.

## Eichfrist according to the ERP
If your ERP keeps an Eichfrist of its own, pass it in the `eichfrist` column. nameplate
compares it with the period it derives from the facts itself. It never becomes the period.
The preview counts the discrepancies and shows, for each, how nameplate computes. A
discrepancy is a hint, not an error: often the ERP is missing a re-verification or the
extension of a sampling lot.

On commit, nameplate keeps the ERP's latest statement per device, as a statement, with the
day of the import. If it differs, that is the [Befund](@/docs/findings.md) (finding) `erp`,
until a later import brings a matching period. An empty column changes nothing: what the ERP
does not say revokes nothing. The device's period stays as nameplate derives it.

## Rejections
Every rejected row names row, column, value and a stable code. The most common:

| Code | Means |
|---|---|
| `value-missing` | a required field is empty |
| `code-unknown` | the value is not in the profile's code table |
| `date-invalid` | not a date in any of the profile's formats |
| `flag-malformed`, `marking-unreadable`, `building-malformed` | manufacturer, marking or building key unreadable |
| `number-twice`, `identification-twice`, `slot-twice`, `row-duplicate` | duplicated within the file |
| `bauart-inconsistent` | the same Bauart with different Anlage 7 rows |
| `row-missing` | an unknown Bauart without an Anlage 7 row |
| `installed-missing`, `removed-before-installed` | installation missing or after the removal |
| `number-taken`, `identification-taken`, `slot-taken` | already taken in the register |
| `place-differs`, `removal-unknown`, `device-retired` | does not fit the device's history |

nameplate rejects the whole file on `file-too-large` (over 64 MiB), `rows-too-many` (over
1,000,000 rows), `encoding-invalid`, `header-missing`, `column-missing`, `column-ambiguous`
and `profile-unknown`.

## Over HTTP
| Call | Response |
|---|---|
| `GET /api/v1/profiles` | the profiles with their columns |
| `POST /api/v1/imports/preview?profile=sap-isu` | the preview (`nameplate.import/1`) |
| `POST /api/v1/imports?profile=sap-isu&basis=…&by=mk` | 201 with `import`, 409 `register-changed` |

The request body is the file as the ERP writes it, as `text/csv`. As with recording facts:
only from this machine (`host-refused`), only `text/csv` (`media-type-unsupported`), at most
64 MiB (`request-too-large`). Pass back the `basis` value from the preview. Everything else is
in the [API](@/docs/api.md).

```sh
curl -s -X POST 'http://127.0.0.1:8080/api/v1/imports/preview?profile=sap-isu' \
  -H 'Content-Type: text/csv' --data-binary @bestand.csv
```

## Limits
A row describes a device's current installation, not its whole installation history. A
device that moved twice between two exports appears with its latest place. Re-verifications,
sampling lots and extensions enter the register as [facts](@/docs/api.md), not through the
column list. The import does not change a Bauart already in the register; correct it with a
fact.
