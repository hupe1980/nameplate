+++
title = "MCP"
description = "Das Register für KI-Assistenten: Geräte, Plätze, Fälligkeit und Horizont über das Model Context Protocol, nur lesend, mit derselben Herleitung wie der Schreibtisch."
weight = 90

[extra]
group = "Anbinden"
+++

„Welche Gaszähler in der Südstadt werden 2027 fällig, und warum dieser hier schon 2026?"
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

Jedes Werkzeug ist das Gegenstück einer [API](@/docs/api.md)-Anfrage und antwortet mit
genau deren JSON (`structuredContent`, mit Ausgabeschema), dazu einem deutschen Satz, der
das Ergebnis zusammenfasst. Was der Assistent sagt, lässt sich so an der Herleitung prüfen.

| Werkzeug | Eingabe | Gegenstück |
|---|---|---|
| `horizon` | `on`, `known_at` | `GET /api/v1/horizon` |
| `due` | `on`, `year`, `overdue`, `bauart`, `stock`, `cursor`, `limit` | `GET /api/v1/due` |
| `device` | `key`, `on`, `known_at` | `GET /api/v1/devices/{key}` |
| `place` | `key`, `on`, `known_at` | `GET /api/v1/places/{key}` |
| `search` | `q` | `GET /api/v1/search` |

Eine Ablehnung (etwa ein unbekanntes Gerät) kommt als Werkzeugfehler mit `code: detail`,
damit der Assistent sie lesen und anders fragen kann.

## Nur lesen

Alle Werkzeuge tragen `readOnlyHint: true`. Ein Assistent kann nichts erfassen und nichts
berichtigen; Fakten kommen nur über `POST /api/v1/facts` oder `nameplated record`, also von
einem System oder Menschen, der dafür einsteht.

Der Server ist zustandslos (keine Sitzungen) und prüft den `Host`-Kopf: nur `localhost`,
`127.0.0.1` und `::1` kommen durch, so dass eine fremde Webseite ihn nicht über DNS-Rebinding
erreicht. Wie alles an `nameplated` bindet er nur an Loopback; siehe
[Betrieb](@/docs/betrieb.md#was-du-davorstellen-musst).
