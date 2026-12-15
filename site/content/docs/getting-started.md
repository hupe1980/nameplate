+++
title = "Getting started"
description = "From an empty machine to a register of 48,000 utility meters in five minutes: PostgreSQL, schema, the Musterstadt sample data and the web desk."
weight = 10

[extra]
group = "Get started"
+++

This page takes you from a clean checkout to a running register with sample data, then
records one fact of your own. You need Rust 1.94.1 or newer, Node.js 26 or newer and Docker
(or your own PostgreSQL 18). `just doctor` tells you what is missing; `just dev` does steps 1
to 4 in one go, with the desk on hot reload.

## 1. Fetch and build
```sh
git clone https://github.com/hupe1980/nameplate && cd nameplate
cargo build --release -p nameplated
(cd desk && npm ci && npm run build)     # the desk, into desk/dist
```

## 2. The database
```sh
docker compose up -d                     # PostgreSQL 18 on 127.0.0.1:55434
```

The Compose setup creates two roles: `nameplate_owner` owns the schema, `nameplate_app` may
only read and append facts. Production is meant to work the same way; see
[Operations](@/docs/operations.md).

```sh
export NAMEPLATE_OWNER_URL=postgres://nameplate_owner:nameplate_owner@127.0.0.1:55434/nameplate
export NAMEPLATE_DATABASE_URL=postgres://nameplate_app:nameplate_app@127.0.0.1:55434/nameplate
./target/release/nameplated schema       # creates the schema, as owner
```

## 3. Stadtwerke Musterstadt
Musterstadt is a fictional *Messstellenbetreiber* (metering point operator, see the
[glossary](@/docs/glossary.md#messstellenbetreiber)): 48,000 electricity, gas, water and
heat meters with installations, exchanges, re-verifications, sampling lots and corrections,
reproducible from a fixed seed.

```sh
./target/release/nameplated seed         # ×1, seed 1; --scale 20 for just under a million
```

## 4. The desk
```sh
./target/release/nameplated serve
```

Open <http://127.0.0.1:8080>. The desk speaks German. Its start page, the
[Fristenhorizont](@/docs/desk.md), shows when the *Eichfristen* (verification
periods, see the [glossary](@/docs/glossary.md#eichfrist)) end; click a number to get the
list, click a device to get its derivation. `⌘K` (or `Ctrl+K`) searches.

## 5. A fact of your own
Everything the register knows arrived as a [fact](@/docs/register.md). For example, a
meter is removed:

```sh
device=$(curl -s localhost:8080/api/v1/devices/E-0005308 | jq -r .id)
jq -nc --arg id "$(uuidgen | tr A-Z a-z)" --arg device "$device" \
       --arg now "$(date -u +%FT%TZ)" --arg day "$(date +%F)" \
  '{id: $id, recorded_at: $now, effective: $day, source: "einstieg",
    kind: "removed", device: $device}' \
  | ./target/release/nameplated record
```

The device's page shows the removal in its history; its period was derived again in the
same step. Facts also arrive through the [API](@/docs/api.md).

## Just one period?
For a single period you need no register: the [calculator](@/calculator.md) runs in the
browser, the [command line](@/docs/command-line.md) in a terminal.

```console
$ nameplate eichfrist 6.3 M19
Die Eichfrist endet am 31.12.2027.
```

The answer is German: "The verification period ends on 31.12.2027", followed by every step
with the provision it rests on.
