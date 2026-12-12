+++
title = "Anmeldung"
slug = "anmeldung"
description = "nameplated im Netz: Zugriffstokens nach RFC 9068 von deinem Identity-Provider, Scopes zum Lesen und Schreiben, Metadaten nach RFC 9728."
weight = 112

[extra]
group = "Betreiben"
+++

Ohne Anmeldung lauscht `nameplated` nur auf dieser Maschine. Mit Anmeldung darf es an jeder
Adresse lauschen, und jede Anfrage an `/api/` und `/mcp` braucht ein Zugriffstoken deines
Identity-Providers (Keycloak, Entra ID, Auth0, Zitadel …). nameplate stellt keine Tokens aus
und kennt keine Passwörter: es prüft nur.

## Einrichten

| Variable | Bedeutung |
|---|---|
| `NAMEPLATE_AUTH_ISSUER` | der Aussteller, genau wie im Token (`iss`), etwa `https://login.example.de/realms/stadtwerke` |
| `NAMEPLATE_AUTH_AUDIENCE` | die Zielgruppe (`aud`), die deine Tokens für nameplate tragen |
| `NAMEPLATE_AUTH_JWKS_FILE` | die öffentlichen Schlüssel des Ausstellers als JWK-Set in einer Datei |
| `NAMEPLATE_PUBLIC_URL` | die Adresse, unter der nameplate erreichbar ist, `https://` ohne Pfad |

Alle vier oder keine; eine halbe Einrichtung verweigert den Start. Die Schlüssel liest
nameplate aus einer Datei und nie über das Netz: Du legst fest, welchem Schlüssel es traut,
und rollst ihn selbst. Angenommen werden RSA (RS256), P-256 (ES256) und Ed25519 (EdDSA),
jeder nur mit seinem eigenen Algorithmus; geheime Schlüssel (`oct`) nicht.

## Was ein Token können muss

Ein Zugriffstoken nach RFC 9068: ein JWT mit `typ` `at+jwt`, signiert mit einem Schlüssel
aus der Datei, mit `iss` und `aud` wie eingestellt, gültig (`exp`, `nbf`, 60 Sekunden
Spielraum) und mit `sub`. ID-Tokens und unsignierte Tokens zählen nicht.

| Scope | darf |
|---|---|
| `nameplate:read` | lesen: jedes `GET`, und die MCP-Werkzeuge, die nur lesen |
| `nameplate:write` | auch schreiben: Fakten, Abgleich, Pläne, Lose, Aufträge |

Wer schreibt, wird mit seinem `sub` erfasst, etwa beim Erledigen eines Hinweises an einem
[Auftrag](@/docs/work-requests.de.md).

## Antworten

| Antwort | Wann |
|---|---|
| `401` `sign-in-required` | kein Token |
| `401` `token-invalid` | abgelaufen, falscher Aussteller oder falsche Zielgruppe, falsche Signatur |
| `403` `scope-insufficient` | ein Lese-Token will schreiben |

Jede `401` trägt `WWW-Authenticate: Bearer resource_metadata="…"` (RFC 6750). Unter
`/.well-known/oauth-protected-resource` stehen die Metadaten nach RFC 9728: Adresse,
Aussteller, Scopes. Ein Client findet so allein heraus, wo er ein Token bekommt.

## Der Schreibtisch

Der Schreibtisch selbst ist eine statische Seite; seine Anfragen an `/api/` brauchen das Token.
Stell ein Gateway davor, das anmeldet und das Zugriffstoken als `Authorization: Bearer`
weiterreicht, etwa [oauth2-proxy](https://oauth2-proxy.github.io/oauth2-proxy/) mit
`--pass-access-token` hinter Caddy oder nginx. TLS übernimmt das Gateway.

## Ohne Anmeldung

Ohne die vier Einstellungen bindet `nameplated` nur an `127.0.0.1` oder `::1` und verweigert
jede andere Adresse. Schreiben darf dann nur, wer mit einem `Host` dieser Maschine kommt: eine
fremde Webseite kann über DNS-Rebinding nichts erfassen. Die Proben (`NAMEPLATE_OPS_BIND`)
folgen derselben Regel; der Listener für [Rückmeldungen](@/docs/work-requests.de.md#ruckmeldungen)
und [Gateways](@/docs/gateways.de.md) darf immer im Netz stehen, weil jede Zustellung signiert ist.

Einzige Ausnahme ist der Schalter `NAMEPLATE_DEV_PUBLIC=true` für die Entwicklung im
Container ([Betrieb](@/docs/operations.de.md#im-netz)). Die Prüfung des `Host` bleibt auch dann.
