# nameplate-events

The CloudEvents catalogue of the nameplate asset register: `de.nameplate.fact.recorded` and
`de.nameplate.frist.changed`, their payloads, JSON Schemas and envelope. For a receiver (an
ERP, a work-order system, a data warehouse) as much as for the register. `no_std` and
dependency-free by default; `serde` adds the payload types, `envelope` the CloudEvents 1.0
envelope.

```rust
use nameplate_events::{FACT_RECORDED, find};

let ty = find("de.nameplate.fact.recorded").expect("in the catalogue");
assert_eq!(ty, &FACT_RECORDED);
```

Part of [nameplate](https://github.com/hupe1980/nameplate):
[events and webhooks](https://hupe1980.github.io/nameplate/docs/events/) ·
[API reference](https://docs.rs/nameplate-events).

## License

Licensed under either of MIT or Apache-2.0, at your option.
