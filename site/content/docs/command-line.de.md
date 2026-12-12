+++
title = "Kommandozeile"
slug = "kommandozeile"
description = "Zwei Programme: nameplate rechnet eine Frist oder ein Los, nameplated führt das Register. Jeder Befehl, jede Option."
weight = 30

[extra]
group = "Loslegen"
+++

## nameplate: die Regel

`nameplate` braucht keine Datenbank. Es beantwortet dieselben Fragen wie der
[Rechner](@/calculator.de.md), mit denselben Bytes.

```sh
cargo install nameplate
```

```console
$ nameplate eichfrist 6.3 M19
Die Eichfrist endet am 31.12.2027.

Warum?
  1. Elektronischer Elektrizitätszähler …: Anlage 7 Nr. 6.3 → 8 Jahre
  2. Kennzeichnung „M19": Metrologie-Kennzeichnung „M" mit den letzten zwei Ziffern des Jahres → 2019
  3. In Verkehr gebracht im Jahr 2019 vermutet → Fristbeginn 2019
  4. Rechnerisches Ende im Jahr 2027 …; die Eichfrist endet erst mit dem Ende dieses Jahres → 31.12.2027
```

Unter jedem Schritt steht im Terminal der Wortlaut der Vorschrift.

| Befehl | Was |
|---|---|
| `nameplate eichfrist <zeile> [<kennzeichnung>]` | die Frist eines Geräts |
| `nameplate stichprobe …` | der Plan eines Loses; siehe [Stichprobe](@/docs/sampling.de.md) |
| `nameplate losnummer <nummer>` | eine Losnummer nach GM-VA SPV Anhang 7, Stelle für Stelle |
| `nameplate anlage7` | die 32 Zeilen der Anlage 7 mit ihren Fristen |
| `nameplate rule` | eine Anfrage [`nameplate.rule/1`](@/docs/contract.de.md) von stdin |
| `nameplate quellen` | jede zitierte Vorschrift mit Fundstelle und Zahl der Zitate; der [Regelwächter](@/docs/ai.de.md#der-regelwachter) liest `--json` |

Andere Fristbeginne als die Kennzeichnung:

```sh
nameplate eichfrist 5.5.1 --verified 2020-03-15                  # geeicht am
nameplate eichfrist 6.3 --placed-on-market 2019-05-02            # nachweislich in Verkehr gebracht
nameplate eichfrist 6.3 --reverified 2024-05-10 --previous-last-day 2023-12-31
nameplate eichfrist 6.3 M19 --application 2027-09-01             # MessEG § 38
nameplate eichfrist 6.1 M11 --tests-began 2027 --extended 5      # Los bestanden
nameplate eichfrist 6.3 M19 --early-end 2025-03-03 --ground 4    # MessEG § 37 Abs. 2
```

`--json` gibt jede Antwort als JSON aus. Exit-Codes: `0` beantwortet, `1` abgelehnt (die
Ablehnung nennt Code, Feld und Grund), `2` Aufruf falsch.

Einen ERP-Export prüft `nameplate` ohne Register, und für einen neuen Export schlägt es ein
Profil vor (siehe [Abgleich](@/docs/erp-import.de.md)):

```sh
nameplate import zaehlerliste.csv                        # Profil standard
nameplate import bestand.csv --profile sap-isu --json
nameplate profile zaehlerliste.csv > stadtwerke.toml     # Vorschlag auf stdout, Hinweise auf stderr
nameplate import zaehlerliste.csv --profile stadtwerke.toml
```

`nameplate import` endet mit `0`, wenn jede Zeile lesbar ist, mit `1`, wenn Zeilen
abgewiesen sind, und mit `2`, wenn Datei oder Profil nicht lesbar sind.

## nameplated: das Register

`nameplated` braucht PostgreSQL 18; die Verbindung kommt aus der Umgebung, siehe
[Betrieb](@/docs/operations.de.md#einstellungen). Jeder Befehl kennt `--json`.

| Befehl | Was |
|---|---|
| `nameplated schema` | legt das Schema in einer leeren Datenbank an (braucht `NAMEPLATE_OWNER_URL`); steht es schon, bleibt es |
| `nameplated seed [--scale N] [--seed S] [--on TAG]` | erzeugt Stadtwerke Musterstadt in einem leeren Register; ×1 sind 48.000 Geräte. `--once` lässt ein gefülltes stehen, `--sites DATEI` schreibt dazu erfundene Anschriften für fieldlink |
| `nameplated seed --export DATEI` | schreibt Musterstadt als [Spaltenliste](@/docs/erp-import.de.md#die-spaltenliste), ohne Datenbank |
| `nameplated import DATEI [--profile P]` | die [Vorschau](@/docs/erp-import.de.md#die-vorschau) eines ERP-Exports gegen das Register; schreibt nichts |
| `nameplated import DATEI --commit --by KÜRZEL` | Vorschau und Übernahme in einem Schritt, als ein Änderungssatz |
| `nameplated record` | erfasst Fakten von stdin: einen, oder eine Liste von höchstens 10.000, in einer Transaktion |
| `nameplated device <kennung>` | ein Gerät, über jede seiner Kennungen |
| `nameplated place <platz>` | was an einem Platz eingebaut ist |
| `nameplated find '<abfrage>'` | die Geräte zu einer [Abfrage](@/docs/queries.de.md), nach Fälligkeit |
| `nameplated findings` | die [Befunde](@/docs/findings.de.md), die dringendsten zuerst |
| `nameplated horizon` | Fristen je Bauart und Jahr |
| `nameplated plan new --title T --scope '<abfrage>' --start JJJJ-MM --capacity N` | die Vorschau eines [Plans](@/docs/plans.de.md); mit `--compare N`, `--separate`, `--target TAG`, `--reason imsys --notice TAG`; mit `--save` als Entwurf gespeichert |
| `nameplated plans` | alle Pläne |
| `nameplated lots --land NW --capacity 60` | die [Lose](@/docs/lots.de.md), die rettbaren zuerst |
| `nameplated lot <id> --land NW --capacity 60` | ein Los als Countdown; mit `--losakte DATEI` die Losakte, mit `--category 4.3` in anderer Kategorie |
| `nameplated plan show <plan>` | ein Plan, über seine Id oder Nummer (`P-3`), mit Wellen und Fortschritt |
| `nameplated plan commit <id> --by KÜRZEL` | einen Entwurf festschreiben |
| `nameplated plan withdraw <plan> --by KÜRZEL --why GRUND` | einen festgeschriebenen Plan zurückziehen |
| `nameplated work show <plan>\|<auftrag> [--state S,…]` | die [Aufträge](@/docs/work-requests.de.md) eines Plans, oder einer mit Zeilen und Hinweisen |
| `nameplated work export <plan>` | die Aufträge eines Plans als JSON Lines |
| `nameplated work receive` | eine Rückmeldung von stdin übernehmen, wie zugestellt |
| `nameplated rederive [--apply]` | jede Frist neu herleiten; ohne `--apply` nur berichten |
| `nameplated serve [--bind ADR] [--desk DIR] [--today TAG]` | Schreibtisch, API, MCP, Ereignisse und Aufträge ausliefern |
| `nameplated propose query '<frage>'` | eine Frage als [Abfrage](@/docs/queries.de.md), vom Modell vorgeschlagen und vom Parser geprüft; braucht `NAMEPLATE_MODEL` |
| `nameplated propose profile DATEI [--profile P]` | ein Profil für einen Export, den `P` schlecht liest, über die ganze Datei beurteilt; Exit 1, wenn es schlechter liest |
| `nameplated eval <satz>[,<satz>…] [--dir evals] [--perturbed] [--report DATEI]` | ein Modell auf [Eval-Sätzen](@/docs/ai.de.md#messen-bevor-du-vertraust) messen: `questions`, `bauarten`, `dialects`, `nameplates` oder `all`; Exit 1 unter der Schwelle. `--report` schreibt Modell, Rechner und Ergebnis als JSON |
| `nameplated healthcheck` | Exit 0, wenn die Probe eines laufenden `serve` bereit meldet; für Container ohne Shell |

Alle lesenden Befehle nehmen `--on` für den Stichtag; `device` und `place` dazu
`--known-at` für den Kenntnisstand. `find` blättert mit `--cursor` (der `next_cursor` der vorigen
Seite) und `--limit`; `horizon` reicht mit `--to` bis zu einem Jahr. Lehnt nameplate eine
Abfrage ab, zeigt ein `^` auf die Stelle, und der Befehl endet mit Code 2.

```console
$ nameplated find 'befund:vorzeitig sparte:strom' --limit 2
53 Geräte · Befund Eingebaut, Eichfrist vorzeitig beendet · Sparte Strom · Stichtag 02.11.2026
04.01.2025  E-0009017    XMB Beispielzähler eHZ-B vorzeitig beendet DE9999901234500000000000000007729  [vorzeitig]
15.01.2025  E-0045371    XMA Musterzähler E3      vorzeitig beendet DE9999901234500000000000000039008  [vorzeitig]
… weiter mit --cursor 2025-01-15_015678de-8c10-7b26-a20c-e509714002f1.7e1b5fc0
```

Mit einem Modell (siehe [KI-Vorschläge](@/docs/ai.de.md)) schlägt `propose` vor und schreibt nichts;
`eval` misst, ob du dem Modell trauen kannst. Ohne `NAMEPLATE_MODEL` misst `eval` die
Referenzantworten der Sätze selbst.

```console
$ nameplated propose query 'Gaszähler, deren Frist 2027 endet'
sparte:gas frist:2027
KI-generiert: Vorschlag eines Sprachmodells (Art. 50 KI-Verordnung). Prüfe ihn, bevor du ihn übernimmst. (anthropic:claude-sonnet-5-5)
$ nameplated propose profile stadtwerk.csv > stadtwerk.toml
Liest besser. Abgelehnt: 200 → 0 von 200 Zeilen; anders gelesen: 0.
KI-generiert: …
$ nameplated eval all
questions: 100.0 % (200 von 200 Fragen als dieselbe Abfrage); Schwelle 90 % – bestanden
bauarten: 100.0 % (500 von 500 Bauarten mit derselben Zeile, Ausnahme oder Rückfrage); Schwelle 95 % – bestanden
dialects: 100.0 % (1000 von 1000 Zeilen gleich gelesen); Schwelle 99 % – bestanden
nameplates: 100.0 % (300 von 300 im schwächsten Feld richtig gelesen); Schwelle 95 % – bestanden
…
Modell: reference:evals
```

```console
$ nameplated record < fakten.json
1.204 Fakten erfasst.
$ nameplated rederive
55.973 Geräte geprüft in 1.0 s: 0 weichen ab (0 früher fällig, 0 später).
```
