+++
title = "Operations"
description = "Running nameplated: the container image, the demo with fieldlink, settings, PostgreSQL roles, health probes, logs, network exposure and measured performance."
weight = 110

[extra]
group = "Operate"
+++

`nameplated` is a single program with no state outside PostgreSQL. You can restart it,
replace it or run several instances; everything it knows lives in the database.

## Container
Every release ships as an image for amd64 and arm64, with the desk built in, on distroless,
without a shell, running as the user `nonroot`:

```sh
docker pull ghcr.io/hupe1980/nameplate-nameplated:0.5.0
gh attestation verify oci://ghcr.io/hupe1980/nameplate-nameplated:0.5.0 --owner hupe1980
```

The verification uses Sigstore to prove that the image was built from this repository by its
release workflow; the SBOM and the provenance attestation (SLSA) are attached to the image
itself. For Kubernetes or Compose, pin the digest rather than the tag; 0.5.0 is
`ghcr.io/hupe1980/nameplate-nameplated@sha256:eebf5a5ecf73c350609562abc5c473daf1be8783a405d688fce7a86f54427d72`. The image
runs `serve`, and since it has no shell, `nameplated healthcheck` calls the probe itself.
`nameplated schema` and `nameplated seed` run from the same image as one-off containers.

## Demo
`just demo` starts nameplate next to fieldlink 0.5.0, both loaded with the fictitious utility
Stadtwerke Musterstadt and sharing one identity provider that issues RFC 9068 tokens:

| | Address |
|---|---|
| Desk and API | `http://127.0.0.1:8080` |
| fieldlink | `http://127.0.0.1:8090` |
| Callbacks and imsys | `http://127.0.0.1:8280` |

`just rehearsal` then plays a plan through, from committing it to the new meter in the
register ([work requests](@/docs/work-requests.md#with-fieldlink)). If a port is taken, pick
another with `NAMEPLATE_DEMO_PORT`, `NAMEPLATE_DEMO_HOOKS_PORT` or `FIELDLINK_DEMO_PORT`.
`just demo-down` tears everything down. Every key the demo uses is in the repository: never
use any of them in production.

## Settings
Every setting comes from the environment, prefixed `NAMEPLATE_`. Secrets can come from a
file instead (`…_FILE`, for Docker or Kubernetes secrets); setting both is an error, so it is
never unclear which value applies. Secrets never appear in a log.

| Variable | Meaning | Default |
|---|---|---|
| `NAMEPLATE_DATABASE_URL` / `_FILE` | Connection as the runtime role | – |
| `NAMEPLATE_OWNER_URL` / `_FILE` | Connection as the owner, only for `nameplated schema` | – |
| `NAMEPLATE_HTTP_BIND` | Address for the desk, the API and MCP | `127.0.0.1:8080` |
| `NAMEPLATE_OPS_BIND` | Address for the probes | port of the HTTP address + 100 |
| `NAMEPLATE_HOOKS_BIND` | Address for [callbacks](@/docs/work-requests.md#outcomes) from the field service and the state of the [gateways](@/docs/gateways.md) | off |
| `NAMEPLATE_WORK_HOOK_SECRET` / `_FILE` | The field service's `whsec_…` key | – |
| `NAMEPLATE_GATEWAY_HOOK_SECRET` / `_FILE` | imsys's `whsec_…` key | – |
| `NAMEPLATE_AUTH_ISSUER`, `_AUDIENCE`, `_JWKS_FILE`, `NAMEPLATE_PUBLIC_URL` | [Sign-in](@/docs/sign-in.md); all four or none | off: loopback only |
| `NAMEPLATE_DEV_PUBLIC` | `true`: no sign-in on any address, for example in a container. Development only | `false` |
| `NAMEPLATE_ALLOW_HOSTS` | Comma-separated hosts that may receive events and work requests over plain `http://` | – |
| `NAMEPLATE_DESK_DIR` | The built desk | `desk/dist` |
| `NAMEPLATE_LOG` | Filter in `tracing` syntax, e.g. `info,nameplated=debug` | `info` |
| `NAMEPLATE_LOG_FORMAT` | `json` or `text` | `json`, except in a terminal |
| `NAMEPLATE_PROFILE_DIR` | Directory of your own [profiles](@/docs/erp-import.md#profiles) (`*.toml`) for the ERP import | – |
| `NAMEPLATE_WEBHOOK_URL` | Receiver of the [events](@/docs/events.md#delivered-webhooks) | off |
| `NAMEPLATE_WEBHOOK_SECRET` / `_FILE` | `whsec_…` key for signing | – |
| `NAMEPLATE_MODEL` | The model for [AI proposals](@/docs/ai.md), `<provider>:<model>`: `anthropic`, `openai`, `gemini`, `chat` (any Chat Completions API) | off: nameplate proposes nothing |
| `NAMEPLATE_MODEL_KEY` / `_FILE` | The provider's key; never appears in a response or a log | – |
| `NAMEPLATE_MODEL_URL` | A different provider address, such as Ollama or vLLM in your own data centre; required for `chat`, and enough on its own for `openai` without a key | the provider's |
| `NAMEPLATE_MODEL_EFFORT` | How much a model reasons before answering: `none`, `minimal`, `low`, `medium`, `high` | the model's |
| `NAMEPLATE_MODEL_PROCESSOR` | `true` if the provider is your data processor: it then sees photos and whole rows | `false` |
| `NAMEPLATE_WORK_URL` and `NAMEPLATE_WORK_*` | Receiver of the [work requests](@/docs/work-requests.md#settings) and its token | off: shadow mode |

## PostgreSQL
nameplate needs PostgreSQL 18 and two roles:

- **`nameplate_owner`** owns the schema and the tables. Only `nameplated schema` connects as
  this role. A second run recognises the schema by its fingerprint and leaves it alone; it
  refuses the schema of a different version. There are no migrations before 1.0.
- **`nameplate_app`** is the runtime role. It may read and append facts, but it cannot change
  or delete a fact or touch the schema. The register stays append-only even if the code has a
  bug. It may maintain the statistics of the plans (`MAINTAIN`), so PostgreSQL does not have
  to guess after a plan is committed.

`deploy/postgres/init.sql` creates the runtime role; `compose.yaml` shows a complete setup for
development. Exclusion constraints in the database guarantee that no two devices ever occupy
the same place in the same role at the same time, even with concurrent writers.

## Probes
The probes answer on their own address, never on the public one: a browser cannot reach a
probe, and a probe cannot reach the desk.

| Path | Response |
|---|---|
| `GET /livez` | `200 {"name": "nameplated", "version": "0.5.0"}` while the process is alive |
| `GET /readyz` | `200 {"ready": true, "probes": {"postgres": {"state": "up"}}, "info": {…}}`, otherwise `503` with what it is waiting for; `info.webhook` shows event delivery, `info.work` the delivery of work requests |

The database is checked every five seconds. If it fails, `/readyz` turns `503`, and the API
answers `503 store-unavailable` instead of hanging.

## Shutdown
On `SIGTERM` or `Ctrl+C`, `nameplated` stops accepting new connections, gives running
requests up to two seconds to finish and exits.

## Logs
One event per line, as JSON, with timestamp, level, target and fields; readable text in a
terminal. The content of facts never appears in the log.

## On the network
Without [sign-in](@/docs/sign-in.md), `nameplated` binds only to loopback addresses and
refuses to start on any other (`NotLoopback`). With sign-in it may listen on any address; a
reverse proxy such as Caddy or nginx in front handles TLS.

In a container, loopback is not the host's loopback: to publish the port you must bind to
`0.0.0.0`. Without sign-in that works only with `NAMEPLATE_DEV_PUBLIC=true`, never by
accident: the start logs a warning, `/readyz` reports it under `info.exposure`, and
nameplated refuses the switch together with sign-in. Publish such a port only on
`127.0.0.1`.

Events and work requests leave this machine only over `https://`; to this machine itself
they may also go over `http://`. On your own network, for example between Compose services,
list the hosts for that in `NAMEPLATE_ALLOW_HOSTS`.

Every response carries a strict Content Security Policy, `X-Content-Type-Options: nosniff`,
`Referrer-Policy: no-referrer`, `X-Frame-Options: DENY` and
`Cross-Origin-Opener-Policy: same-origin`; HTML is never cached. Errors come as
`application/problem+json` (RFC 9457) with `status`, `code` and a German `detail`.

## Performance
Musterstadt ×20 is 1,117,261 devices and 2,711,259 facts. `just perf` loads it into a
separate database, asks each question 21 times over HTTP and takes the median; any response
other than 200 counts as a failure. Measured on 7 December 2026 on a laptop (Apple M4 Pro,
PostgreSQL 18 in Docker):

| Question | Budget | Measured |
|---|---|---|
| one device page | < 100 ms | 4 ms |
| search for an identifier | < 100 ms | 1 ms |
| the first page of all devices, with total count | < 500 ms | 29 ms |
| `frist:2030` | < 500 ms | 58 ms |
| `befund:überfällig sparte:gas` | < 500 ms | 147 ms |
| `bauart:Muster* -hersteller:XMA ist:eingebaut` | < 500 ms | 374 ms |
| all *Befunde* (findings), with the oldest cases | < 500 ms | 363 ms |
| the deadline horizon | < 300 ms | 145 ms |
| all lots, assessed | < 1 s | 375 ms |
| one lot | < 500 ms | 214 ms |
| the lot file of the largest lot | < 2 s | 291 ms |
| `los:<id>`, with total count | < 500 ms | 267 ms |
| preview of a plan over 188,411 devices | < 2 s | 639 ms |
| `plan:P-1`, with total count | < 500 ms | 223 ms |
| all findings, with this plan | < 500 ms | 464 ms |
| the deadline horizon, with this plan | < 300 ms | 149 ms |
| recording a lot's [*Bescheid*](@/docs/lots.md#decision) (the authority's decision) for 4,821 devices, once | < 10 s | 2.0 s |
| re-derive every *Eichfrist* | < 10 min | 29 s |

Two things keep it there: `nameplated seed` runs `VACUUM (ANALYZE)` afterwards, so the
planner does not work from empty statistics, and PostgreSQL in Docker needs more than the
default 64 MB of `/dev/shm` for parallel queries (`compose.yaml` sets 512 MB).
