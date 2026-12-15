# Changelog

## 0.6.0 (2026-12-15)

Evidence: two open models measured on all four eval sets, the stack's REF-4 read as written,
and the demo on fieldlink 0.6.0. No schema change.

- **A `409` is waited for.** Under REF-4 a `409` says the receiver is still processing the
  first send; the request stays `ready` and is sent again, never `rejected`. Only `400` and
  `422` are final. For `409`, `429` and `503` a `Retry-After` in seconds sets the next
  attempt (at most one hour), and the receiver's words stay on the request as its last error.
- **Bauart proposals decide after they reason.** The schema's keys were sorted, so a model
  had to fill `exempt` before saying anything: both measured models exempted almost every
  meter. The answer is now `{reason, verdict}`, the verdict one of the listed rows, `exempt` or
  `question`, enforced while decoding; when the devices' DIN numbers agree on a medium, only
  its rows are offered. **Breaking** for a stand-in that scripts the model's raw answer.
- **Measured**: all four sets with `qwen3:8b` and `qwen3.6:35b-a3b` on Ollama, reports in
  `evals/results/`. Neither passes a gate; the 35B model reaches 36.0 / 55.4 / 0.0 / 59.3 %.
  The AI page's table is checked against `evals/results/` on every site build.
- **Demo** on fieldlink 0.6.0, native on arm64; every pulled image pinned by digest.
- `just dev`: database, schema, Musterstadt once, the daemon and the desk with hot reload.
  `NAMEPLATE_POSTGRES_PORT` now moves the URLs too, not only the container.
- Root `AGENTS.md`. agentplane 0.64.
- Site: descriptions say what nameplate is (the installed base, not only the calculator); the
  operations page shows how to read the image digest instead of pinning one release's.
- New screenshots: gateways, a device's gateway operation, a plan's Aufträge. Fixed: one open
  line reads „1 Zeile mit offenen Hinweisen“.
- The web UI is the **Desk** in German too (was „Schreibtisch"): docs, daemon messages, and
  the German page at `/de/docs/desk/` (was `/de/docs/schreibtisch/`).

## 0.5.0 (2026-12-12)

nameplate runs beside the stack's other platforms: as a signed image, in a demo with
fieldlink, and with the gateways' operation from imsys. **Breaking**: the schema changed (no
migration; recreate the database).

- **Gateways**: imsys's `de.imsys.gateway.state.changed`, signed under Standard Webhooks, on
  the hooks listener at `/hooks/gateway-state` (`NAMEPLATE_GATEWAY_HOOK_SECRET`). The latest
  revision per gateway is kept, with the meters it hears; only a broken contract is refused,
  so imsys's ordered stream never stalls. Five new Befunde: `zertifikat-abgelaufen` and
  `stumm` under the new severity ● *Betrieb gestört*, `gateway-unbekannt`, `fremder-zähler`
  and `zertifikat-endet`, quoting BSI TR-03109-4 and MsbG § 25. `/api/v1/gateways`, MCP
  `list_gateways`, the desk's **Gateways** and „Betrieb (imsys)" on a gateway's page. DIN
  43863-5 identifications take a hex fabrication block (`ETST0A12345678`).
- **Image** `ghcr.io/hupe1980/nameplate-nameplated` for amd64 and arm64: distroless,
  nonroot, the desk inside, an SBOM, SLSA provenance and a Sigstore attestation
  (`gh attestation verify`). `nameplated healthcheck` probes without a shell.
- **In a container**: `NAMEPLATE_DEV_PUBLIC=true` serves without sign-in on any address,
  for development only, warned and shown on `/readyz`. `NAMEPLATE_ALLOW_HOSTS` names the
  hosts that events and work requests may reach over plain `http://`.
- **Demo and rehearsal**: `just demo` runs nameplate beside fieldlink 0.5.0 with one identity
  provider; `just rehearsal` plays roadmap step 1, from a committed plan to the new meter
  in the register, and judges it.
- **AI**: `NAMEPLATE_MODEL_EFFORT` (`none` … `high`); `openai` with only a URL reaches a
  local Responses API (Ollama, vLLM). `nameplated eval` takes several sets and writes a
  report with `--report`; the first score of a local model is in `evals/results/`: qwen3:8b passes no gate.
- `nameplated schema` leaves a schema it finds in place and refuses another version's;
  `seed --once` leaves a filled register, `seed --sites` writes invented addresses for
  fieldlink. Musterstadt's Bauarten carry approval numbers.
- **nameplate-core** speaks of work requests (TMF697) and names no contract: the
  `work-request@1` name, dataschema and document checks moved to `nameplated`.
- **Site** in English, and in German under `/de/`, with a glossary of the German legal
  metrology terms; every page and file name is English.
- **English names**: the eval sets are `questions`, `bauarten`, `dialects`, `nameplates` (`eval all`);
  a confirmed AI correction's source is `ai:<kind>:<model>:<handle>` (kinds `query`, `profile`,
  `bauart`, `nameplate`); the rule watch is `scripts/rule-watch.mjs`.
- `metering` 0.36; the Regelstand names it.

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
