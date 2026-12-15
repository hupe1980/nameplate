+++
title = "Gateways"
slug = "gateways"
description = "Den Betrieb der Smart-Meter-Gateways neben dem Register sehen: imsys meldet Zertifikat, letzten Kontakt und gehörte Zähler; nameplate macht daraus Befunde."
weight = 49

[extra]
group = "Verstehen"
+++

Das Register weiß, wo ein Smart-Meter-Gateway eingebaut ist. Ob es läuft, weiß der
Gateway-Administrator. [imsys](https://hupe1980.github.io/imsys/) meldet nameplate dafür bei
jeder Änderung den ganzen Zustand eines Gateways; nameplate behält den neuesten und legt ihn
neben das Register. Wo beide nicht zusammenpassen oder der Betrieb gestört ist, entsteht ein
[Befund](@/docs/findings.de.md).

## Was imsys meldet

Je Gateway, unter seiner Kennung nach DIN 43863-5 (`ETST0A12345678`):

- Firmware und Edition der TR-03109 (`1.1` oder `2.0`),
- das Ende seines TLS-Zertifikats,
- den letzten Kontakt,
- die Zähler, die es über wM-Bus hört, je Hersteller und Seriennummer,
- ob es aktiv ist.

Die Kennung nimmt nameplate in Großbuchstaben; der Fabrikationsblock ist hexadezimal, `00` bis
`FE`. Eine Kennung, die kein Gerät im Register trägt, bleibt als `gateway-unbekannt` sichtbar.

## Befunde

| Wort | wann | |
|---|---|---|
| `zertifikat-abgelaufen` | das Zertifikat eines aktiven Gateways ist abgelaufen | ● Betrieb gestört |
| `stumm` | seit mehr als 14 Tagen kein Kontakt | ● Betrieb gestört |
| `gateway-unbekannt` | imsys betreibt es, das Register kennt die Kennung nicht | ◆ Daten fehlen |
| `fremder-zähler` | es hört einen Zähler, den das Register woanders eingebaut führt | ◆ Daten fehlen |
| `zertifikat-endet` | das Zertifikat endet in den nächsten 90 Tagen | ▲ Frist |

Ein Gateway, das imsys als nicht aktiv meldet, hat keine Befunde mehr. Wie jeder Befund ist
auch dieser hergeleitet: der nächste Zustand von imsys beendet ihn.

## Auf dem Desk

**Gateways** listet alle, die imsys meldet, mit Filtern für unbekannte, Zertifikate, stumme
und fremde Zähler; jede Zahl steht am Filter.

{{ <shot name="gateways" alt="Drei Gateways von imsys: eines dem Register unbekannt, eines stumm, eines mit endendem Zertifikat, das einen anderswo eingebauten Zähler hört" /> }}

Auf der Seite eines Gateways steht unter
„Betrieb (imsys)" sein letzter Zustand und jeder Zähler, den es hört, mit seinem Einbauort
im Register.

{{ <shot name="device-gateway" alt="Betrieb (imsys) auf der Seite eines Gateways: Zertifikatsende, letzter Kontakt, Firmware und ein gehörter Zähler, den das Register anderswo eingebaut hat" /> }}

## Anbinden

imsys stellt `de.imsys.gateway.state.changed` als CloudEvent zu, signiert nach Standard
Webhooks, an `POST /hooks/gateway-state` auf dem Listener für Rückmeldungen:

```sh
export NAMEPLATE_HOOKS_BIND=0.0.0.0:8280
export NAMEPLATE_GATEWAY_HOOK_SECRET_FILE=/run/secrets/imsys   # whsec_…
```

imsys stellt der Reihe nach zu und hält jede weitere Meldung zurück, bis eine bestätigt ist.
Deshalb lehnt nameplate nur ab, was den Vertrag bricht:

| Antwort | wann |
|---|---|
| `204` | behalten, oder älter als der behaltene Stand (Revision, dann Zeit) und still verworfen |
| `400` | kein CloudEvent |
| `401` | ohne gültige Signatur, oder älter als fünf Minuten |
| `413`, `415` | größer als 1 MiB, oder kein JSON |
| `422 gateway-invalid` | ein anderes Ereignis, Daten außerhalb des Schemas oder mehr als 1.000 Zähler; `detail` nennt die Stelle |
| `503` | die Datenbank antwortet nicht; imsys stellt erneut zu |

Freitext wie die Firmware kürzt nameplate auf 200 Zeichen und entfernt Steuerzeichen.
`just gateway-example` schickt drei Zustände an ein laufendes `just serve`: ein Zertifikat,
das bald endet, ein stummes Gateway und eines, das das Register nicht kennt.

`GET /api/v1/gateways?filter=` liefert dasselbe wie der Desk, für KI-Assistenten
heißt es `list_gateways` ([MCP](@/docs/mcp.de.md)).
