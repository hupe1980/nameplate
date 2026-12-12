+++
title = "Your own service"
description = "Build your own Rust service beside nameplate: with nameplate-service it reads settings, reports readiness, checks sign-in and signed webhooks like nameplated."
weight = 105

[extra]
group = "Integrate"
+++

The frame `nameplated` runs in is a library of its own:
[`nameplate-service`](https://docs.rs/nameplate-service). A service you build beside it, such
as an adapter to your ERP or a receiver for [events](@/docs/events.md), is configured,
monitored and secured the same way. The library holds no domain logic; that lives in
`nameplate-core`.

```toml
[dependencies]
nameplate-service = "0.5"
axum = "0.8"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

## What is in it
| Module | What it does for you |
|---|---|
| `config` | settings from `NAMEPLATE_<KEY>`, secrets also from `NAMEPLATE_<KEY>_FILE` |
| `health` | `/livez` and `/readyz` with named dependencies |
| `serve` | public listener, probe listener, webhook listener; loopback without sign-in |
| `auth` | [sign-in](@/docs/sign-in.md): access tokens per RFC 9068, scopes, metadata per RFC 9728 |
| `webhook` | sign and verify Standard Webhooks |
| `problem` | errors as `application/problem+json` with a fixed code and a German sentence |
| `headers` | security headers and Content Security Policy on every response |
| `telemetry` | JSON logs to stderr, filtered with `NAMEPLATE_LOG` |
| `database` | PostgreSQL pool with readiness probe |
| `shutdown` | `SIGTERM`, then an orderly drain |
| `desk` | serve a built single-page app next to the API |

## A small service
The complete example is
[`crates/nameplate-service/examples/own_daemon.rs`](https://github.com/hupe1980/nameplate/blob/main/crates/nameplate-service/examples/own_daemon.rs)
and runs with `cargo run -p nameplate-service --example own_daemon`. The core:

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

With that, the service has:

- `/livez` and `/readyz` on a port of their own (`NAMEPLATE_OPS_BIND`); ready only once every
  declared dependency is up;
- without sign-in only `127.0.0.1`; with `NAMEPLATE_AUTH_*` any address and a token for
  `/api/`; the signed-in caller is in the header `x-nameplate-caller`, otherwise it is absent;
- a separate listener (`NAMEPLATE_HOOKS_BIND`) that knows only the webhook route;
- the same headers, logs and error shape as `nameplated`.

## Verifying webhooks
```rust
async fn hook(State(key): State<Arc<Key>>, headers: HeaderMap, body: Bytes)
    -> Result<StatusCode, Problem>
{
    let id = webhook::verify_headers(&key, &headers, &body, unix_now())
        .map_err(|_| Problem::new(StatusCode::UNAUTHORIZED, "signature-invalid", "Signatur ungültig."))?;
    // only now read the body; use `id` to deduplicate
    Ok(StatusCode::NO_CONTENT)
}
```

`verify_headers` checks the timestamp (±5 minutes) and the signature in constant time and
returns the `webhook-id`. With `webhook::headers` you sign yourself, for example in a test.

## And the domain logic?
What a device is, when a period ends, what a *Befund* (finding) is: that lives in
[`nameplate-core`](https://docs.rs/nameplate-core), without network or database. From other
languages you reach the same rules through the [contract nameplate.rule/1](@/docs/contract.md).
