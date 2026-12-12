# nameplate-core

The domain of the nameplate asset register: the Eichfrist (legal verification period of a
German utility meter) with its Herleitung, sampling lots, the query, the Befunde, plans and
work requests, and which device is installed where, as of a day and as known at a time.

No I/O, no clock, no panics, and wasm-clean: the same rule answers in the browser, on the
command line and in the register.

```rust
let answer = nameplate_core::rule::answer(r#"{"op":"eichfrist","row":"6.3","start":{"marking":"M19"}}"#);
assert!(answer.contains(r#""last_day":"2027-12-31""#));
```

Part of [nameplate](https://github.com/hupe1980/nameplate):
[derivation](https://hupe1980.github.io/nameplate/docs/derivation/) ·
[contract `nameplate.rule/1`](https://hupe1980.github.io/nameplate/docs/contract/) ·
[API reference](https://docs.rs/nameplate-core).

## License

Licensed under either of MIT or Apache-2.0, at your option.
