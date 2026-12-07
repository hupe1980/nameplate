+++
title = "Kommandozeile"
description = "Zwei Programme: nameplate rechnet eine Frist oder ein Los, nameplated führt das Register. Jeder Befehl, jede Option."
weight = 30

[extra]
group = "Loslegen"
+++

## nameplate: die Regel

`nameplate` braucht keine Datenbank. Es beantwortet dieselben Fragen wie der
[Rechner](@/rechner.md), mit denselben Bytes.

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
| `nameplate stichprobe …` | der Plan eines Loses; siehe [Stichprobe](@/docs/stichprobe.md) |
| `nameplate losnummer <nummer>` | eine Losnummer nach GM-VA SPV Anhang 7, Stelle für Stelle |
| `nameplate anlage7` | die 32 Zeilen der Anlage 7 mit ihren Fristen |
| `nameplate rule` | eine Anfrage [`nameplate.rule/1`](@/docs/vertrag.md) von stdin |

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

## nameplated: das Register

`nameplated` braucht PostgreSQL 18; die Verbindung kommt aus der Umgebung, siehe
[Betrieb](@/docs/betrieb.md#einstellungen). Jeder Befehl kennt `--json`.

| Befehl | Was |
|---|---|
| `nameplated schema` | legt das Schema in einer leeren Datenbank an (braucht `NAMEPLATE_OWNER_URL`) |
| `nameplated seed [--scale N] [--seed S] [--on TAG]` | erzeugt Stadtwerke Musterstadt in einem leeren Register; ×1 sind 48.000 Geräte |
| `nameplated record` | erfasst Fakten von stdin: einen, oder eine Liste von höchstens 10.000, in einer Transaktion |
| `nameplated device <kennung>` | ein Gerät, über jede seiner Kennungen |
| `nameplated place <platz>` | was an einem Platz eingebaut ist |
| `nameplated due` | die Fälligkeitsliste, älteste zuerst |
| `nameplated horizon` | Fristen je Bauart und Jahr |
| `nameplated rederive [--apply]` | jede Frist neu herleiten; ohne `--apply` nur berichten |
| `nameplated serve [--bind ADR] [--desk DIR] [--today TAG]` | Schreibtisch, API, MCP und Ereignisse ausliefern |

Alle lesenden Befehle nehmen `--on` für den Stichtag; `device` und `place` dazu
`--known-at` für den Kenntnisstand. `due` filtert mit `--year`, `--until` und `--overdue` und
blättert mit `--cursor` (der `next_cursor` der vorigen Seite) und `--limit`; `horizon` reicht mit
`--to` bis zu einem Jahr.

```console
$ nameplated record < fakten.json
1.204 Fakten erfasst.
$ nameplated rederive
55.973 Geräte geprüft in 1.0 s: 0 weichen ab (0 früher fällig, 0 später).
```
