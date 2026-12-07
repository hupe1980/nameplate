# Changelog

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
