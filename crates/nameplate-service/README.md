# nameplate-service

The service shell of the nameplate asset register for a daemon of your own: settings, probes, sign-in, Standard Webhooks, telemetry, problem+json and hardened headers.

A daemon built on it is configured, probed and secured exactly like `nameplated`:

- `NAMEPLATE_<KEY>` settings, `NAMEPLATE_<KEY>_FILE` secrets;
- `/livez` and `/readyz` on their own listener, ready once every declared dependency is up,
  and a probe of its own for an image without a shell;
- loopback only, unless sign-in is configured (RFC 9068 access tokens, scopes
  `nameplate:read` and `nameplate:write`, RFC 9728 metadata) or, for development in a
  container, `NAMEPLATE_DEV_PUBLIC=true`;
- a separate listener for signed webhooks; Standard Webhooks signing and verification;
- RFC 9457 problems, a strict content security policy, JSON logs, graceful shutdown.

```sh
cargo run -p nameplate-service --example own_daemon
```

Part of [nameplate](https://github.com/hupe1980/nameplate): [build your own service](https://hupe1980.github.io/nameplate/docs/own-service/) ·
[API reference](https://docs.rs/nameplate-service).

## License

Licensed under either of MIT or Apache-2.0, at your option.
