+++
title = "Eigener Dienst"
slug = "eigener-dienst"
description = "Einen eigenen Rust-Dienst neben nameplate bauen: mit nameplate-service liest er Einstellungen, meldet Bereitschaft, prüft Anmeldung und signierte Webhooks wie nameplated selbst."
weight = 105

[extra]
group = "Anbinden"
+++

Der Rahmen, in dem `nameplated` läuft, ist eine eigene Bibliothek:
[`nameplate-service`](https://docs.rs/nameplate-service). Ein Dienst, den du daneben baust,
etwa ein Adapter zu deinem ERP oder ein Empfänger für [Ereignisse](@/docs/events.de.md),
wird damit genauso eingestellt, überwacht und abgesichert. Fachliches enthält die Bibliothek
nicht; das steht in `nameplate-core`.

```toml
[dependencies]
nameplate-service = "0.5"
axum = "0.8"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

## Was drin ist

| Modul | Was es dir abnimmt |
|---|---|
| `config` | Einstellungen aus `NAMEPLATE_<KEY>`, Geheimnisse auch aus `NAMEPLATE_<KEY>_FILE` |
| `health` | `/livez` und `/readyz` mit benannten Abhängigkeiten |
| `serve` | öffentlicher Listener, Proben-Listener, Listener für Webhooks; Loopback ohne Anmeldung |
| `auth` | [Anmeldung](@/docs/sign-in.de.md): Zugriffstokens nach RFC 9068, Scopes, Metadaten nach RFC 9728 |
| `webhook` | Standard Webhooks signieren und prüfen |
| `problem` | Fehler als `application/problem+json` mit festem Code und deutschem Satz |
| `headers` | Sicherheits-Header und Content Security Policy für jede Antwort |
| `telemetry` | JSON-Logs nach stderr, gefiltert mit `NAMEPLATE_LOG` |
| `database` | PostgreSQL-Pool mit Bereitschaftsprobe |
| `shutdown` | `SIGTERM`, dann geordnet auslaufen |
| `desk` | eine gebaute Single-Page-App neben der API ausliefern |

## Ein kleiner Dienst

Das vollständige Beispiel liegt unter
[`crates/nameplate-service/examples/own_daemon.rs`](https://github.com/hupe1980/nameplate/blob/main/crates/nameplate-service/examples/own_daemon.rs)
und läuft mit `cargo run -p nameplate-service --example own_daemon`. Der Kern:

```rust
let me = nameplate_service::identity!();
nameplate_service::telemetry::init(me);

let readiness = Readiness::new().expecting("settings");
let mut server = Server::new(me, readiness.clone(), Shutdown::new())
    .with(Router::new().route("/api/v1/hello", get(hello)))
    .signed_in(SignIn::from_env()?);
if let Some(secret) = config::secret("HOOK_SECRET")? {
    let key = Arc::new(Key::parse(secret.expose())?);
    let hooks = Router::new().route("/hooks/demo", post(hook)).with_state(key);
    server = server.with_hooks(serve::hooks_address()?.unwrap_or(HOOKS), hooks);
}
readiness.up("settings");
server.run(serve::public_address("127.0.0.1:8070")?).await?;
```

Damit hat der Dienst:

- `/livez` und `/readyz` auf eigenem Port (`NAMEPLATE_OPS_BIND`); bereit erst, wenn jede
  erklärte Abhängigkeit oben ist;
- ohne Anmeldung nur `127.0.0.1`, mit `NAMEPLATE_AUTH_*` jede Adresse und ein Token für
  `/api/`; wer angemeldet ist, steht im Header `x-nameplate-caller`, sonst fehlt er;
- einen getrennten Listener (`NAMEPLATE_HOOKS_BIND`), der nur die Webhook-Route kennt;
- dieselben Header, Logs und Fehlerform wie `nameplated`.

## Webhooks prüfen

```rust
async fn hook(State(key): State<Arc<Key>>, headers: HeaderMap, body: Bytes)
    -> Result<StatusCode, Problem>
{
    let id = webhook::verify_headers(&key, &headers, &body, unix_now())
        .map_err(|_| Problem::new(StatusCode::UNAUTHORIZED, "signature-invalid", "Signatur ungültig."))?;
    // erst jetzt den Body lesen; `id` zum Entdoppeln
    Ok(StatusCode::NO_CONTENT)
}
```

`verify_headers` prüft Zeitstempel (±5 Minuten) und Signatur in konstanter Zeit und gibt die
`webhook-id` zurück. Mit `webhook::headers` signierst du selbst, etwa im Test.

## Und die Fachlichkeit?

Was ein Gerät ist, wann eine Frist endet, was ein Befund ist: das steht in
[`nameplate-core`](https://docs.rs/nameplate-core), ohne Netz und ohne Datenbank. Aus anderen
Sprachen erreichst du dieselben Regeln über den [Vertrag nameplate.rule/1](@/docs/contract.de.md).
