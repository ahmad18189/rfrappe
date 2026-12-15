# Development and test image for the SRS profile: Linux, CPython 3.14, Node 24, Rust.
# Base images are pinned by digest (multi-arch indexes, so amd64 and arm64 both resolve);
# baseline.json records them with the versions found inside. To move a pin, change it here and
# in baseline.json together and re-run tools/baseline-install: a new pin needs new evidence.
ARG RUST_VERSION=1.100.1
FROM node:24-trixie-slim@sha256:dba4ec110a0d6a2f5c030319586a231e634325e344b80577e25f9cbf303aa6f7 AS node
FROM rust:${RUST_VERSION}-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578 AS rust

FROM python:3.14-slim-trixie@sha256:03d49e06b761277805c529646a538515c22d7b1e2240fc62b704b0e027a2ae2e
# `file` is needed by the framework's `restore`, which checks the backup's type with it.
RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential pkg-config git curl ca-certificates file \
        mariadb-client libmariadb-dev redis-tools redis-server cron supervisor nginx \
    && rm -rf /var/lib/apt/lists/*

COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
    && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx \
    && npm install -g yarn@1.22.22

COPY --from=rust /usr/local/rustup /usr/local/rustup
COPY --from=rust /usr/local/cargo /usr/local/cargo
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH \
    CARGO_TARGET_DIR=/target
RUN rustup component add rustfmt clippy

# uv installs the apps' Python packages; rbench and Bench both call it.
RUN pip install --no-cache-dir uv==0.13.15

RUN useradd --create-home --shell /bin/bash frappe \
    && mkdir -p /target /benches /usr/local/cargo/registry \
    && chown -R frappe:frappe /target /benches /usr/local/cargo /usr/local/rustup
USER frappe
# Where tools/install puts rbench, as `pip install --user` does for bench.
ENV PATH=/home/frappe/.local/bin:$PATH
WORKDIR /workspace
CMD ["bash"]
