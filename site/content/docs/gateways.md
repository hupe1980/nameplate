+++
title = "Gateways"
description = "See smart meter gateway operation next to the register: imsys reports certificate, last contact and meters heard; nameplate turns mismatches into Befunde."
weight = 49

[extra]
group = "Understand"
+++

The register knows where a [smart meter gateway](@/docs/glossary.md#smart-meter-gateway) is
installed. Whether it is running, the gateway administrator knows. So
[imsys](https://hupe1980.github.io/imsys/) sends nameplate a gateway's complete state on
every change; nameplate keeps the latest and lays it next to the register. Where the two do
not match or operation is disrupted, a [*Befund*](@/docs/findings.md) (finding) arises.

## What imsys reports
Per gateway, under its identifier per [DIN 43863-5](@/docs/glossary.md#din-43863-5)
(`ETST0A12345678`):

- firmware and the edition of TR-03109 (`1.1` or `2.0`),
- the end of its TLS certificate,
- the last contact,
- the meters it hears over wM-Bus, by manufacturer and serial number,
- whether it is active.

nameplate takes the identifier in upper case; the production block is hexadecimal, `00` to
`FE`. An identifier no device in the register carries stays visible as `gateway-unbekannt`.

## Befunde
The words are the values for `befund:` in a [query](@/docs/queries.md); the severities
are as the desk shows them, in German.

| Word | When | |
|---|---|---|
| `zertifikat-abgelaufen` | the certificate of an active gateway has expired | ● Betrieb gestört (operation disrupted) |
| `stumm` | no contact for more than 14 days | ● Betrieb gestört |
| `gateway-unbekannt` | imsys operates it, the register does not know the identifier | ◆ Daten fehlen (data missing) |
| `fremder-zähler` | it hears a meter the register has installed elsewhere | ◆ Daten fehlen |
| `zertifikat-endet` | the certificate ends within the next 90 days | ▲ Frist (deadline) |

A gateway imsys reports as inactive has no Befunde. Like every Befund, these are derived:
the next state from imsys ends them.

## On the desk
**Gateways** lists every gateway imsys reports, with filters for unknown ones, certificates,
silent ones and foreign meters; each filter shows its count.

{{ <shot name="gateways" alt="Three gateways from imsys: one unknown to the register, one silent, one whose certificate ends and that hears a meter installed elsewhere" /> }}

On a gateway's page,
„Betrieb (imsys)" shows its last state and every meter it hears, with where the register has
that meter installed.

{{ <shot name="device-gateway" alt="Betrieb (imsys) on a gateway's page: certificate end, last contact, firmware, and a heard meter the register has installed at another place" /> }}

## Connecting imsys
imsys delivers `de.imsys.gateway.state.changed` as a CloudEvent, signed per Standard
Webhooks, to `POST /hooks/gateway-state` on the listener for incoming deliveries:

```sh
export NAMEPLATE_HOOKS_BIND=0.0.0.0:8280
export NAMEPLATE_GATEWAY_HOOK_SECRET_FILE=/run/secrets/imsys   # whsec_…
```

imsys delivers in order and holds back every further message until one is acknowledged. So
nameplate rejects only what breaks the contract:

| Answer | When |
|---|---|
| `204` | kept, or older than the kept state (revision, then time) and silently dropped |
| `400` | not a CloudEvent |
| `401` | no valid signature, or older than five minutes |
| `413`, `415` | larger than 1 MiB, or not JSON |
| `422 gateway-invalid` | a different event, data outside the schema, or more than 1,000 meters; `detail` names the spot |
| `503` | the database does not answer; imsys delivers again |

nameplate truncates free text such as the firmware to 200 characters and strips control
characters. `just gateway-example` sends three states to a running `just serve`: a
certificate that ends soon, a silent gateway and one the register does not know.

`GET /api/v1/gateways?filter=` returns the same as the desk; for AI assistants it is
`list_gateways` ([MCP](@/docs/mcp.md)).
