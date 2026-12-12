+++
title = "MCP"
slug = "mcp"
description = "Eichfristen für KI-Assistenten: Befunde, Geräte, Plätze, Pläne, Aufträge, Lose und Horizont per Model Context Protocol, nur lesend, mit Herleitung."
weight = 90

[extra]
group = "Anbinden"
+++

„Welche Gaszähler in der Südstadt werden 2027 fällig, und warum dieser hier schon 2026?“
Ein Assistent, der das [Model Context Protocol](https://modelcontextprotocol.io) spricht,
kann das Register so fragen. `nameplated serve` bietet dafür einen MCP-Server unter `/mcp`,
auf derselben Adresse wie Schreibtisch und API.

## Verbinden

Claude Code:

```sh
claude mcp add --transport http nameplate http://127.0.0.1:8080/mcp
```

Oder in der `.mcp.json` eines Projekts, für jeden Client, der Streamable HTTP spricht:

```json
{ "mcpServers": { "nameplate": { "type": "http", "url": "http://127.0.0.1:8080/mcp" } } }
```

Ein Client, der nur lokale Prozesse startet, erreicht den Server über eine Brücke:

```json
{ "mcpServers": { "nameplate": {
    "command": "npx", "args": ["-y", "mcp-remote", "http://127.0.0.1:8080/mcp"] } } }
```

## Werkzeuge

Jedes Werkzeug ist das Gegenstück einer [API](@/docs/api.de.md)-Anfrage und antwortet mit
genau deren JSON (`structuredContent`, mit Ausgabeschema), dazu einem deutschen Satz, der
das Ergebnis zusammenfasst. Was der Assistent sagt, lässt sich so an der Herleitung prüfen.

| Werkzeug | Eingabe | Gegenstück |
|---|---|---|
| `horizon` | `on`, `known_at` | `GET /api/v1/horizon` |
| `list_findings` | `on` | `GET /api/v1/findings` |
| `find_devices` | `q`, `on`, `cursor`, `limit` | `GET /api/v1/devices` |
| `device` | `key`, `on`, `known_at` | `GET /api/v1/devices/{key}` |
| `place` | `key`, `on`, `known_at` | `GET /api/v1/places/{key}` |
| `search` | `q` | `GET /api/v1/search` |
| `list_plans` | | `GET /api/v1/plans` |
| `get_plan` | `id` (Id oder `P-3`) | `GET /api/v1/plans/{id}` |
| `plan_work` | `id`, `state`, `after` | `GET /api/v1/plans/{id}/work` |
| `work_request` | `reference` | `GET /api/v1/work/{reference}` |
| `list_lots` | `land`, `capacity`, `on` | `GET /api/v1/lots` |
| `get_lot` | `id`, `land`, `capacity`, `on`, `category` | `GET /api/v1/lots/{id}` |
| `list_gateways` | `filter`, `on` | `GET /api/v1/gateways` |

Eine Ablehnung (etwa ein unbekanntes Gerät) kommt als Werkzeugfehler mit `code: detail`,
damit der Assistent sie lesen und anders fragen kann; bei einer [Abfrage](@/docs/queries.de.md)
mit der Stelle, an der sie hakt, und dem nächsten bekannten Wort. Ein Assistent, der „welche
Gaszähler sind überfällig?" beantworten soll, ruft `find_devices` mit
`befund:überfällig sparte:gas` und kann jede Zeile mit `device` begründen.

## Nur lesen

Alle Werkzeuge tragen `readOnlyHint: true`. Ein Assistent kann nichts erfassen, nichts
berichtigen und keinen Plan anlegen oder festschreiben; Fakten kommen nur über `POST /api/v1/facts` oder `nameplated record`, also von
einem System oder Menschen, der dafür einsteht.

Der Server ist zustandslos (keine Sitzungen). Ohne Anmeldung bindet er nur an Loopback und
lässt nur den `Host` `localhost`, `127.0.0.1` und `::1` durch, so dass eine fremde Webseite ihn
nicht über DNS-Rebinding erreicht. Mit [Anmeldung](@/docs/sign-in.de.md) braucht jede Anfrage
ein Token; `nameplate:read` genügt, denn der Server liest nur.
