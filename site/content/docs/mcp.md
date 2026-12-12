+++
title = "MCP"
description = "Verification periods for AI assistants: findings, devices, places, plans, work requests, lots and horizon over the Model Context Protocol, read-only, with derivation."
weight = 90

[extra]
group = "Integrate"
+++

“Which gas meters in the south of town fall due in 2027, and why is this one due in 2026
already?” An assistant that speaks the [Model Context Protocol](https://modelcontextprotocol.io)
can ask the register questions like this. `nameplated serve` offers an MCP server for it at
`/mcp`, on the same address as the desk and the API.

## Connect
Claude Code:

```sh
claude mcp add --transport http nameplate http://127.0.0.1:8080/mcp
```

Or in a project's `.mcp.json`, for any client that speaks Streamable HTTP:

```json
{ "mcpServers": { "nameplate": { "type": "http", "url": "http://127.0.0.1:8080/mcp" } } }
```

A client that only starts local processes reaches the server through a bridge:

```json
{ "mcpServers": { "nameplate": {
    "command": "npx", "args": ["-y", "mcp-remote", "http://127.0.0.1:8080/mcp"] } } }
```

## Tools
Every tool is the counterpart of an [API](@/docs/api.md) request and answers with exactly
its JSON (`structuredContent`, with an output schema), plus one German sentence that
summarises the result. What the assistant says can thus be checked against the derivation.

| Tool | Input | Counterpart |
|---|---|---|
| `horizon` | `on`, `known_at` | `GET /api/v1/horizon` |
| `list_findings` | `on` | `GET /api/v1/findings` |
| `find_devices` | `q`, `on`, `cursor`, `limit` | `GET /api/v1/devices` |
| `device` | `key`, `on`, `known_at` | `GET /api/v1/devices/{key}` |
| `place` | `key`, `on`, `known_at` | `GET /api/v1/places/{key}` |
| `search` | `q` | `GET /api/v1/search` |
| `list_plans` | | `GET /api/v1/plans` |
| `get_plan` | `id` (id or `P-3`) | `GET /api/v1/plans/{id}` |
| `plan_work` | `id`, `state`, `after` | `GET /api/v1/plans/{id}/work` |
| `work_request` | `reference` | `GET /api/v1/work/{reference}` |
| `list_lots` | `land`, `capacity`, `on` | `GET /api/v1/lots` |
| `get_lot` | `id`, `land`, `capacity`, `on`, `category` | `GET /api/v1/lots/{id}` |
| `list_gateways` | `filter`, `on` | `GET /api/v1/gateways` |

`on` is the *[Stichtag](@/docs/glossary.md#stichtag)* (as-of date), `known_at` the
*[Kenntnisstand](@/docs/glossary.md#kenntnisstand)* (what the register knew at that time);
see [Register](@/docs/register.md#two-time-axes).

A refusal (an unknown device, for example) comes as a tool error with `code: detail`, so the
assistant can read it and ask differently; for a [query](@/docs/queries.md), with the
position where it fails and the nearest known word. An assistant asked “which gas meters are
overdue?” calls `find_devices` with `befund:überfällig sparte:gas` and can justify every row
with `device`.

## Read-only
Every tool carries `readOnlyHint: true`. An assistant cannot record anything, correct
anything, or create or commit a plan; facts come only through `POST /api/v1/facts` or
`nameplated record`, that is, from a system or a person who answers for them.

The server is stateless (no sessions). Without sign-in it binds only to loopback and lets
through only the `Host` values `localhost`, `127.0.0.1` and `::1`, so a foreign web page
cannot reach it through DNS rebinding. With [sign-in](@/docs/sign-in.md), every request
needs a token; `nameplate:read` is enough, because the server only reads.
