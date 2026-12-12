# nameplate

The Eichfrist (legal verification period) of a German utility meter with its Herleitung, and
the sampling plan for a lot under GM-VA SPV, on the command line. Every step names its
provision and quotes it; the answers are German, like the law.

```console
$ cargo install nameplate
$ nameplate eichfrist 6.3 M19
Die Eichfrist endet am 31.12.2027.

Warum?
  1. Elektronischer Elektrizitätszähler …: Anlage 7 Nr. 6.3 → 8 Jahre
  2. Kennzeichnung „M19": Metrologie-Kennzeichnung „M" mit den letzten zwei Ziffern des Jahres → 2019
  3. In Verkehr gebracht im Jahr 2019 vermutet → Fristbeginn 2019
  4. Rechnerisches Ende im Jahr 2027 …; die Eichfrist endet erst mit dem Ende dieses Jahres → 31.12.2027
```

| Command | Answers |
|---|---|
| `eichfrist` | when a device's Eichfrist ends, and why |
| `stichprobe` | whether a lot can still be saved by sampling, by when, with which plan |
| `losnummer` | what a nationwide lot number says |
| `anlage7` | the rows of MessEV Anlage 7 nameplate knows |
| `quellen` | where each quotation's wording is published |
| `rule` | a `nameplate.rule/1` request on stdin, JSON out |
| `import`, `profile` | check an ERP export offline; propose a profile for it |

Part of [nameplate](https://github.com/hupe1980/nameplate):
[command line](https://hupe1980.github.io/nameplate/docs/command-line/) ·
[glossary](https://hupe1980.github.io/nameplate/docs/glossary/) ·
[calculator in the browser](https://hupe1980.github.io/nameplate/calculator/).

## License

Licensed under either of MIT or Apache-2.0, at your option.
