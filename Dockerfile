# Development and test image for the SRS profile: Linux, CPython 3.14, Node 24, Rust.
# Tags are release lines, not patch pins; pin digests before the G0 baseline run (SRS p.2).
ARG RUST_VERSION=1.100.1
FROM node:24-trixie-slim AS node
FROM rust:${RUST_VERSION}-slim-trixie AS rust

FROM python:3.14-slim-trixie
# `file` is needed by the framework's `restore`, which checks the backup's type with it.
RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential pkg-config git curl ca-certificates file \
        mariadb-client libmariadb-dev redis-tools redis-server cron supervisor nginx \
    && rm -rf /var/lib/apt/lists/*

COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
    && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx \
    && npm install -g yarn@1

COPY --from=rust /usr/local/rustup /usr/local/rustup
COPY --from=rust /usr/local/cargo /usr/local/cargo
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH \
    CARGO_TARGET_DIR=/target
RUN rustup component add rustfmt clippy

# uv installs the apps' Python packages; rbench and Bench both call it.
RUN pip install --no-cache-dir uv

RUN useradd --create-home --shell /bin/bash frappe \
    && mkdir -p /target /benches /usr/local/cargo/registry \
    && chown -R frappe:frappe /target /benches /usr/local/cargo /usr/local/rustup
USER frappe
# Where tools/install puts rbench, as `pip install --user` does for bench.
ENV PATH=/home/frappe/.local/bin:$PATH
WORKDIR /workspace
CMD ["bash"]
