+++
title = "Sign-in"
description = "nameplated on the network: RFC 9068 access tokens from your identity provider, scopes for reading and writing, protected resource metadata per RFC 9728."
weight = 112

[extra]
group = "Operate"
+++

Without sign-in, `nameplated` listens on this machine only. With sign-in, it may listen on
any address, and every request to `/api/` and `/mcp` needs an access token from your
identity provider (Keycloak, Entra ID, Auth0, Zitadel …). nameplate issues no tokens and
knows no passwords: it only verifies.

## Setup
| Variable | Meaning |
|---|---|
| `NAMEPLATE_AUTH_ISSUER` | the issuer, exactly as in the token (`iss`), e.g. `https://login.example.de/realms/stadtwerke` |
| `NAMEPLATE_AUTH_AUDIENCE` | the audience (`aud`) your tokens for nameplate carry |
| `NAMEPLATE_AUTH_JWKS_FILE` | the issuer's public keys as a JWK set in a file |
| `NAMEPLATE_PUBLIC_URL` | the address nameplate is reachable at, `https://` without a path |

All four or none; a partial setup refuses to start. nameplate reads the keys from a file and
never over the network: you decide which key it trusts, and you roll it yourself. Accepted
are RSA (RS256), P-256 (ES256) and Ed25519 (EdDSA), each only with its own algorithm;
symmetric keys (`oct`) are not.

## What a token must have
An access token per RFC 9068: a JWT with `typ` `at+jwt`, signed with a key from the file,
with `iss` and `aud` as configured, valid (`exp`, `nbf`, 60 seconds of leeway), and with
`sub`. ID tokens and unsigned tokens do not count.

| Scope | Allows |
|---|---|
| `nameplate:read` | reading: every `GET`, and the MCP tools that only read |
| `nameplate:write` | writing as well: facts, ERP import, plans, lots, work requests |

Whoever writes is recorded with their `sub`, for example when settling a note on a
[work request](@/docs/work-requests.md).

## Answers
| Answer | When |
|---|---|
| `401` `sign-in-required` | no token |
| `401` `token-invalid` | expired, wrong issuer or audience, wrong signature |
| `403` `scope-insufficient` | a read token tries to write |

Every `401` carries `WWW-Authenticate: Bearer resource_metadata="…"` (RFC 6750). The metadata
per RFC 9728 is at `/.well-known/oauth-protected-resource`: address, issuer, scopes. A client
can find out on its own where to get a token.

## The desk
The [desk](@/docs/desk.md) itself is a static page; its requests to `/api/` need
the token. Put a gateway in front that signs the user in and passes the access token on as
`Authorization: Bearer`, for example [oauth2-proxy](https://oauth2-proxy.github.io/oauth2-proxy/)
with `--pass-access-token` behind Caddy or nginx. The gateway handles TLS.

## Without sign-in
Without the four settings, `nameplated` binds only to `127.0.0.1` or `::1` and refuses any
other address. Only requests with a `Host` of this machine may write: a foreign web page
cannot record anything via DNS rebinding. The probes (`NAMEPLATE_OPS_BIND`) follow the same
rule; the listener for [field reports](@/docs/work-requests.md#outcomes) and
[gateways](@/docs/gateways.md) may always be on the network, because every delivery is
signed.

The one exception is the switch `NAMEPLATE_DEV_PUBLIC=true` for development in a container
([Operations](@/docs/operations.md#on-the-network)). The `Host` check stays in place even then.
