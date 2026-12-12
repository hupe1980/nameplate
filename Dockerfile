# nameplated with its desk, as one image. Build: `docker build -t nameplate .`
# Base images are pinned by digest (009-zusammenspiel/SR-007); bump them together with the MSRV in Cargo.toml.

# ── the desk ────────────────────────────────────────────────────────────────────
# The desk is the same files on every platform: built once, on the builder's own.
FROM --platform=$BUILDPLATFORM node:24-bookworm-slim@sha256:873f586f3794f52281bd039bf02c048a0be08fde619338f9941bad1eb6b34530 AS desk
WORKDIR /src/desk
COPY desk/package.json desk/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY desk ./
COPY site/sass/_tokens.css /src/site/sass/_tokens.css
RUN npm run build

# ── the daemon ──────────────────────────────────────────────────────────────────
FROM rust:1.94-bookworm@sha256:6ae102bdbf528294bc79ad6e1fae682f6f7c2a6e6621506ba959f9685b308a55 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY services ./services
COPY tools ./tools
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release -p nameplated \
 && install -D target/release/nameplated -t /out/bin \
 && mkdir -p /out/var/lib/nameplate

# ── run ─────────────────────────────────────────────────────────────────────────
FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f
COPY --from=build /out/bin/ /usr/local/bin/
COPY --from=desk /src/desk/dist /usr/share/nameplate/desk
# Where `seed --sites` and an operator's files go; owned by the runtime user, so a named
# volume mounted here starts writable.
COPY --from=build --chown=65532:65532 /out/var/lib/nameplate /var/lib/nameplate
ENV NAMEPLATE_DESK_DIR=/usr/share/nameplate/desk \
    NAMEPLATE_HTTP_BIND=0.0.0.0:8080 \
    NAMEPLATE_OPS_BIND=127.0.0.1:8180
EXPOSE 8080
# The public listener needs sign-in (NAMEPLATE_AUTH_*) on 0.0.0.0, or NAMEPLATE_DEV_PUBLIC=true
# for development; without either, `serve` refuses to start and names both. Probes stay on
# loopback inside the container; the image has no shell and no HTTP client, so the binary
# probes itself.
HEALTHCHECK --interval=10s --timeout=5s --start-period=10s --retries=3 \
    CMD ["/usr/local/bin/nameplated", "healthcheck"]
USER nonroot:nonroot
WORKDIR /var/lib/nameplate
ENTRYPOINT ["/usr/local/bin/nameplated"]
CMD ["serve"]
