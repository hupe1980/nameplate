# Eval sets

One set per kind of AI proposal. `nameplated eval` scores a model on them with
the judges the API uses; below its gate it exits 1.

| Set | Cases | A case is right when | Gate |
|---|---|---|---|
| `questions/` | 200 German questions | the proposed query is the reference query | 90 % |
| `bauarten/` | 500 Bauarten (meters, gateways, Steuerboxen, CLS modules, routers, unclear ones) | same Anlage 7 row, same exemption or a question where the reference asks one | 95 % |
| `dialects/` | 5 exports, 1,000 rows | every row reads as with the reference profile, none refused | 99 % of rows |
| `nameplates/` | 300 plates | each field read as on the plate, an unreadable field left empty; the weakest field counts | 95 % |

```sh
nameplated eval all                                     # the reference answers: 100 %
nameplated eval questions --perturbed                        # each case gets the next one's answer: must fail
NAMEPLATE_MODEL=anthropic:claude-sonnet-5-5 NAMEPLATE_MODEL_KEY_FILE=… nameplated eval all
just evals                                               # regenerate (photos included), then score
```

Without `NAMEPLATE_MODEL`, `eval` answers with `reference:evals`: a stand-in that returns each
case's reference answer. The same stand-in serves the desk with `just serve-ai`.

## Results

`nameplated eval … --report evals/results/<model>.json` writes model, date, version, machine
and the score per set; the reports are committed. The table is in the docs:
[Measured](https://hupe1980.github.io/nameplate/docs/ai/#measured).

## Generated, never collected

`node evals/make.mjs` writes every `cases.jsonl` and the export files from a fixed seed, so a
run on any machine gives the same bytes; CI checks that with `git diff --exit-code -- evals`.
No case holds a person, an address or a real device: serial numbers are invented, places are
Musterstadt's, and the manufacturers are either real makers (EMH, Landis+Gyr, Theben …) or
Musterstadt's test FLAGs (`XMA`, `XMC` …).

`--plates` also renders the plate photos into `nameplates/img/` (gitignored), with the
desk's Playwright and Chrome. Without the photos, `eval nameplates` is skipped. After
regenerating them, restart a running `serve-ai`: the stand-in knows a photo by its SHA-256.

## A case

```json
{"id": "questions-001", "needle": "Frage: Gaszähler, deren Frist 2027 endet",
 "input": {"question": "Gaszähler, deren Frist 2027 endet"}, "reference": {"query": "sparte:gas frist:2027"}}
```

`needle` is how the stand-in recognises the case in a prompt (a plate: its photo's SHA-256).
The first cases of each set are written by hand (`FIXED_QUESTIONS`, `FIXED_PLATES` in
`make.mjs`); the e2e tests and the screenshots use them.
