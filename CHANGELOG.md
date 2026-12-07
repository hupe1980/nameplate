# Changelog

## 0.4.0 (2026-12-08)

Plans reach the field, and the register may leave the machine. **Breaking**: the schema
changed (no migration; recreate the database).

- **Aufträge**: committing a plan freezes each visit as a `work-request@1` Request (TMF697,
  at most 20 lines, `client_reference` `nameplate:plan/P-3/0042`). Without
  `NAMEPLATE_WORK_URL` nothing is sent (Schattenbetrieb); with it, a worker POSTs each one
  with an OAuth client-credentials token and `Idempotency-Key`, once, retried with backoff.
  Outcomes arrive as CloudEvents signed under Standard Webhooks on their own listener
  (`NAMEPLATE_HOOKS_BIND`); a completed line records removal, receipt and installation in
  the old device's role, so the new meter has its Frist. Redelivery records nothing. What
  does not fit becomes a note and the Befund `auftrag`. `/api/v1/plans/{id}/work`,
  `/api/v1/work/{reference}`, `nameplated work show|export|receive`, MCP `plan_work` and
  `work_request`, the plan page's **Aufträge**.
- **Anmeldung**: with `NAMEPLATE_AUTH_ISSUER`, `_AUDIENCE`, `_JWKS_FILE` and
  `NAMEPLATE_PUBLIC_URL`, nameplated binds any address and `/api/` and `/mcp` take RFC 9068
  access tokens (`nameplate:read`, `nameplate:write`), with RFC 6750 challenges and RFC 9728
  metadata. Without them, loopback only as before.
- **nameplate-service** carries both, `auth` and a hooks listener, for a daemon of your own;
  see the example `own_daemon` and the page *Eigener Dienst*.
- J13, the Turnuswechsel end to end (6,000 devices, plan to new Frist), runs as a test.
- cloudevents-kit 0.2, jsonwebtoken 12 (aws-lc-rs).

## 0.3.0 (2026-12-07)

Lots from the register, AI proposals with evals, and a watch on the law. **Breaking**: the
schema changed (no migration; recreate the database).

- **Lose**: the lots a Stichprobe could save (one Bauart, Frist year and prior extensions),
  each with its latest safe test start under GM-VA SPV, the sample and what was checked for
  homogeneity. The Losakte (CSV) for the test body; the Bescheid, entered once, records one
  `lot-extended` fact per member. `/api/v1/lots`, `nameplated lots` and `lot`, MCP `list_lots`
  and `get_lot`, the query key `los:`, the desk's **Lose**. At 1.1 million devices the lots
  answer in 0.4 s.
- **KI-Vorschläge**, optional: a model proposes, nameplate judges, a person commits. A question
  becomes a query; an export gets a profile, judged over the whole file; a Bauart without a
  basis gets an Anlage 7 row or an exemption (Steuerbox, CLS module), checked against its DIN
  numbers; a plate photo is compared with the register field by field. Confirmed values are
  corrections with the source `ki:<kind>:<model>:<handle>`. Marked under Art. 50 of the AI Act;
  photos and whole rows only for a declared processor. `NAMEPLATE_MODEL` (`anthropic`,
  `openai`, `gemini`, `chat`), `/api/v1/proposals`, `nameplated propose`, the desk's ✦ buttons.
- **Evals**: `nameplated eval` scores a model on four generated sets (200 questions, 500
  Bauarten, 5 export dialects, 300 plates) against the gates 90/95/99/95 %.
- **Regelwächter**: `nameplate quellen` and the rule's `quellen` op list every quotation with
  its source; a weekly workflow checks each against the published law and opens an issue when
  one moved.
- Fixed: the buttons inside the device query field acted as its clear button.
- metering 0.34; Rust 1.94.1 at least.

## 0.2.0 (2026-12-07)

What to do, and when: Befunde, a query language, the ERP import and plans. **Breaking**: the
schema changed (no migration; recreate the database), and the due list is gone.

- **Befunde**: eight checks over the register, derived on every read, gravest first: after the
  Eichfrist, after an early end, the ERP states another Frist, no Fristbeginn, a Bauart without
  a basis, due within six months, a planned visit after the Frist, a spare in stock whose Frist
  ran out. Each quotes its rule and
  names a first action. `GET /api/v1/findings`, `nameplated findings`, MCP `list_findings`,
  the desk's **Befunde** inbox.
- **The query**: one grammar for the desk, `GET /api/v1/devices?q=`, `nameplated find` and MCP
  `find_devices`: `frist:2027 sparte:gas -hersteller:EMH`, with `status:`, `ist:`, `zeile:`,
  `bauart:`, `platz:`, `befund:` and `plan:`. A query it cannot read is refused with its
  position and the nearest word. Replaces `GET /api/v1/due`, `nameplated due` and MCP `due`.
- **The import** (`nameplate.import/1`): an ERP export read through a profile
  (`nameplate.profile/1`; built in: `standard` and SAP IS-U's `V_EGER`), previewed, then
  committed as one change set. Re-importing records nothing; the ERP's Eichfrist is kept as
  its claim, never as a Frist. `nameplate import` and `nameplate profile` work offline. The
  desk's **Abgleich** page. 53,566 rows: preview 0.6 s, commit 7.9 s.
- **Plans**: what is due, as visits per month under a capacity, one visit per building across
  media. Scenarios side by side, late devices with their risk days, MsbG § 37 Abs. 2 for
  iMSys. A commit freezes and numbers a plan (`P-1`); progress comes from the register.
  `/api/v1/plans`, `nameplated plan`, MCP `list_plans` and `get_plan`, the desk's **Pläne**.
- **Not every device is a meter**: a Bauart recorded as `exempt` (a Steuerbox, a modem) has
  devices, places and plans but no Frist and no Befund.
- **Buildings**: a place may name its building, an opaque key such as SAP's `HAUS`, never an
  address; on the `installed` fact, in the import and in Musterstadt.
- **metering 0.33**: a lot may be extended again; each decision extends the end the previous
  one left (MessEV § 35 Satz 1). **Breaking**: the contract's `extension` is now
  `extensions`, a list. Citations are spelled as metering spells them: „Satz", not „S.".
- An Eichung for a device with no known Fristbeginn now starts its Frist.
- Problems name the refused request field in `field`, a refused query its `position` and
  `hint`. A list past its ten seconds is `503 query-too-slow`.
- At 1.1 million devices with a committed plan of 188,000, every list and the Befunde summary
  answer in under 450 ms.
- serde_json 1.0.157 (RUSTSEC-2026-0649).

## 0.1.0 (2026-12-07)

The first release: the rule, the register, and the interfaces around them. MSRV 1.94.

- **The rule** (`nameplate-core`): the Eichfrist under MessEV § 34 and the 32 supply-meter
  rows of Anlage 7, with re-verification, disuse, PTB type approvals, MessEG § 37 Abs. 2 and
  § 38; each step quotes its provision. Sampling under GM-VA SPV (plans A, A double, B, the
  latest safe test start) and the Losnummer. `metering` 0.32 recomputes every § 34 date.
- **One contract** `nameplate.rule/1`, answered with the same bytes by the library, the
  `nameplate` command and the calculator in the browser (WebAssembly).
- **The register** `nameplated`: Bauart, Gerät, Platz and Einbau as append-only facts
  (`nameplate.fact/1`) in PostgreSQL 18, on two time axes, with corrections and identity
  checks; every device's Frist re-derived on each fact and stored with its Regelstand.
  At 1.1 million devices: device page 2 ms, due list under 20 ms, horizon 143 ms,
  re-deriving everything 21 s.
- **The desk**: Fristenhorizont, due list, device with Herleitung, life and time travel,
  ⌘K search. WCAG 2.2 AA, light and dark.
- **The interfaces**: REST API with OpenAPI 3.1 and RFC 9457 problems; idempotent fact
  writes; events as CloudEvents (`nameplate-events`) through a feed or signed Standard
  Webhooks; a read-only MCP server.
- **The service shell** (`nameplate-service`): settings with `_FILE` secrets, probes,
  graceful shutdown, JSON logs, problems, hardened headers, the SPA host, webhook signing.
- **Stadtwerke Musterstadt**: a reproducible synthetic utility, 48,000 meters per scale step.

## 0.0.1 (2026-12-06)

- The names `nameplate`, `nameplate-events` and `nameplate-service`, reserved.
- `nameplate-events`: `TYPE_PREFIX` and `is_own_type`.
- `nameplate-service`: `env_var` and `file_var`, the configuration naming rule.
