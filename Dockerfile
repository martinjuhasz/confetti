# conf:etti: build the interface, embed it in the Rust binary, package it in an image without a shell.

FROM node:26.15.1-slim AS frontend
WORKDIR /app/frontend
COPY frontend/package.json frontend/pnpm-lock.yaml frontend/pnpm-workspace.yaml ./
RUN npm install -g "$(node -p 'require("./package.json").packageManager')"
RUN pnpm install --frozen-lockfile
COPY frontend/ ./
RUN pnpm run build

FROM rust:1.101-slim-bookworm AS backend
WORKDIR /app
COPY Cargo.toml Cargo.lock build.rs ./
COPY migrations ./migrations
COPY src ./src
# The guide the service serves at /api/docs is compiled in.
COPY docs ./docs
COPY --from=frontend /app/frontend/build ./frontend/build
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked && cp target/release/confetti /confetti \
 && mkdir /data

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=backend /confetti /usr/local/bin/confetti
# The data directory belongs to the image's unprivileged user (UID 65532).
COPY --from=backend --chown=65532:65532 /data /data
ENV CONFETTI_DATA_DIR=/data CONFETTI_LISTEN=0.0.0.0:8080
VOLUME /data
EXPOSE 8080
USER 65532:65532
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s CMD ["/usr/local/bin/confetti", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/confetti"]
