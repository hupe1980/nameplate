# nameplate: task runner (https://just.systems)
#
# `just` with no arguments lists every recipe.

set shell := ["bash", "-uc"]

# MSRV: keep in sync with `rust-version` in Cargo.toml.
msrv := "1.94.1"

wasm_built := "target/wasm32-unknown-unknown/wasm/nameplate_wasm.wasm"

# The compose database: the owner applies the schema, nameplated runs as the app role.
# NAMEPLATE_POSTGRES_PORT moves it when 55434 is taken.
pg_port := env("NAMEPLATE_POSTGRES_PORT", "55434")
pg := "postgres://{role}:{role}@127.0.0.1:" + pg_port + "/nameplate"
owner_url := replace(pg, "{role}", "nameplate_owner")
app_url := replace(pg, "{role}", "nameplate_app")
wasm_site := "site/static/wasm/nameplate.wasm"
# imsys's signing key for `serve`'s hooks listener: development only, never reused.
dev_gateway_secret := "whsec_zrjCnl7X/tMGZdKaZRWP+Dzl49P74vPZ"

# 📋 List all recipes
default:
    @just --list

# 🩺 Name each missing tool with its fix
doctor:
    #!/usr/bin/env bash
    set -uo pipefail
    missing=0
    need() { if command -v "$1" >/dev/null 2>&1; then echo "✓ $1"; else echo "✗ $1: $2"; missing=1; fi; }
    need cargo "install Rust from https://rustup.rs"
    need node "install Node.js 26 or later from https://nodejs.org"
    need zola "install zola 0.23 (https://www.getzola.org), for the site only"
    need cargo-deny "cargo install cargo-deny"
    need docker "install Docker (or Podman with compose) for PostgreSQL 18"
    need cwebp "brew install webp (or apt install webp), for screenshots only"
    if command -v rustup >/dev/null 2>&1 && ! rustup target list --installed | grep -q wasm32-unknown-unknown; then
        echo "✗ wasm32-unknown-unknown: rustup target add wasm32-unknown-unknown"; missing=1
    fi
    exit $missing

# ✅ Everything CI runs, in CI order (start the database first: just db-up)
ci: fmt-check lint test msrv doc parity site-check deny desk-check evals
    @echo "✅ all checks passed"

# 🎨 Format the workspace
fmt:
    cargo fmt --all

# 🎨 Check formatting
fmt-check:
    cargo fmt --all -- --check

# 📎 Clippy, pedantic, warnings are errors
lint:
    cargo clippy --workspace --all-targets --all-features -- -D warnings

# 🧪 Every test: the golden cases, the contract, the properties, and the store when the database runs
test:
    NAMEPLATE_TEST_DATABASE_URL="${NAMEPLATE_TEST_DATABASE_URL:-{{owner_url}}}" cargo test --workspace --all-features

# 🧪 The tests on the oldest supported Rust
msrv:
    cargo +{{msrv}} test --workspace --all-features

# 📚 API docs, warnings are errors
doc:
    RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps --all-features

# 🧊 The browser module, copied where the calculator loads it
wasm:
    cargo build -p nameplate-wasm --profile wasm --target wasm32-unknown-unknown
    mkdir -p site/static/wasm
    cp {{wasm_built}} {{wasm_site}}

# ⚖️ The module and the command line answer every golden case with the same bytes
parity: wasm
    cargo build -p nameplate
    node scripts/wasm-parity.mjs {{wasm_built}} target/debug/nameplate

# 🌐 Build the site
site: wasm
    cd site && zola build

# 🌐 Serve the site with live reload
site-serve: wasm
    cd site && zola serve

# 🛡️ Build the site and prove the policy holds on every page
site-check: site
    node scripts/site-check.mjs site/public

# 📦 Licences, advisories, sources
deny:
    cargo deny check

# ── The register ─────────────────────────────────────────────────────────────

# 🐘 Start PostgreSQL 18 on 127.0.0.1:55434 (NAMEPLATE_POSTGRES_PORT)
db-up:
    docker compose up -d --wait

# 🐘 Stop it, keeping the data
db-down:
    docker compose down

# 🐘 Drop everything and start empty
db-reset:
    docker compose down --volumes
    docker compose up -d --wait

# 🏗️ Apply the schema to the empty database
schema:
    NAMEPLATE_OWNER_URL={{owner_url}} cargo run -q -p nameplated -- schema

# 🏙️ Stadtwerke Musterstadt: 48,000 meters per scale step, as of the day `serve` shows
seed scale="1" on="2026-11-02":
    NAMEPLATE_DATABASE_URL={{app_url}} cargo run -q --release -p nameplated -- seed --scale {{scale}} --on {{on}}

# 🖥️ The desk and its API at http://127.0.0.1:8080, on a fixed day for stable pictures; imsys's hook at :8280
serve today="2026-11-02": desk-build
    NAMEPLATE_DATABASE_URL={{app_url}} NAMEPLATE_HOOKS_BIND=127.0.0.1:8280 NAMEPLATE_GATEWAY_HOOK_SECRET={{dev_gateway_secret}} cargo run -q -p nameplated -- serve --today {{today}}

# 📡 imsys's gateway states, signed, to a running `just serve`: a certificate ending, a silent gateway, an unknown one
gateway-example:
    NAMEPLATE_GATEWAY_HOOK_SECRET={{dev_gateway_secret}} node scripts/gateway-example.mjs

# 🚚 nameplate and fieldlink 0.6.0 side by side (Compose): desk :8080, fieldlink :8090
demo:
    docker compose -f deploy/demo/compose.yaml up -d --wait

# 🚚 Stop the demo and drop its data
demo-down:
    docker compose -f deploy/demo/compose.yaml down -v

# 🚚 Roadmap step 1 against `just demo`: plan, send, play the field, judge the outcome
rehearsal:
    node scripts/rehearsal.mjs

# ✦ The desk with KI-Vorschläge from the eval sets' reference answers, at :8081 (no network)
serve-ai today="2026-11-02": desk-build
    NAMEPLATE_MODEL=reference:evals NAMEPLATE_MODEL_PROCESSOR=true NAMEPLATE_DATABASE_URL={{app_url}} cargo run -q -p nameplated -- serve --bind 127.0.0.1:8081 --today {{today}}

# ✦ The eval sets regenerated (plate photos rendered) and scored; `model=1` scores NAMEPLATE_MODEL
evals model="":
    node evals/make.mjs --plates
    {{ if model == "" { "env -u NAMEPLATE_MODEL" } else { "" } }} cargo run -q --release -p nameplated -- eval all

# ── The desk ─────────────────────────────────────────────────────────────────

# 📦 Install the desk's dependencies
desk-install:
    cd desk && npm ci

# 🔁 Regenerate the desk's API types from openapi.json
desk-gen:
    cd desk && npm run gen

# ✅ Types, lint, unit tests and build, as CI runs them
desk-check:
    cd desk && npm run check

# 📦 Build the desk into desk/dist
desk-build:
    cd desk && npm run build

# ⚡ The desk with hot reload, against a running nameplated
desk-dev:
    cd desk && npm run dev

# ⚡ Database, schema, Musterstadt (once), daemon :8080, desk with hot reload :5173
dev today="2026-11-02": db-up schema
    #!/usr/bin/env bash
    set -euo pipefail
    NAMEPLATE_DATABASE_URL={{app_url}} cargo run -q --release -p nameplated -- seed --once --on {{today}}
    [ -d desk/node_modules ] || (cd desk && npm ci)
    [ -d desk/dist ] || (cd desk && npm run build)
    NAMEPLATE_DATABASE_URL={{app_url}} NAMEPLATE_HOOKS_BIND=127.0.0.1:8280 NAMEPLATE_GATEWAY_HOOK_SECRET={{dev_gateway_secret}} cargo run -q -p nameplated -- serve --today {{today}} &
    daemon=$!
    trap 'kill $daemon 2>/dev/null' EXIT
    cd desk && npm run dev

# 🎭 Browser tests against a running `just serve` and `just serve-ai`
desk-e2e:
    cd desk && NAMEPLATE_DATABASE_URL={{app_url}} npm run e2e

# 📸 The README's and the site's screenshots, as WebP, from a running `just serve` (seed 1)
screenshots:
    cd desk && npm run screenshots
    cd site/static/screenshots && for f in *.png; do cwebp -quiet -q 82 -m 6 "$f" -o "${f%.png}.webp" && rm "$f"; done

# ⏱️ The budgets at Musterstadt ×20 (about a million devices), in their own database
perf scale="20":
    scripts/perf.sh {{scale}}

# ⏱️ The import's budget: Musterstadt exported, imported into an empty register, imported again
perf-import scale="1":
    scripts/perf-import.sh {{scale}}
