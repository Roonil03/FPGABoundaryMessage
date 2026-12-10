FROM scratch AS project
COPY Cargo.toml Cargo.lock LICENSE README.md text-context.md /
COPY benchmarks/ /benchmarks/
COPY docs/ /docs/
COPY generated/ /generated/
COPY model/ /model/
COPY policy/ /policy/
COPY rtl/ /rtl/
COPY schema/ /schema/
COPY src/ /src/

FROM rust:1.91-bookworm AS build
# The Rust CLI embeds this path so it must match the runtime source directory.
WORKDIR /opt/boundary-gate
COPY --from=project / ./
RUN cargo build --release --locked \
    && c++ -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror -Igenerated \
        model/filter.cpp model/gate.cpp model/auth.cpp -lcrypto -o /tmp/gate-filter

FROM ubuntu:24.04
ARG SOURCE_URL=https://github.com/Roonil03/FPGABoundaryMessage
ARG REVISION=unknown
ARG VERSION=dev
LABEL org.opencontainers.image.title="FPGA order-entry boundary gate" \
      org.opencontainers.image.description="Binary stream filter, profile generator and synthesizable FPGA gate" \
      org.opencontainers.image.source="$SOURCE_URL" \
      org.opencontainers.image.revision="$REVISION" \
      org.opencontainers.image.version="$VERSION" \
      org.opencontainers.image.licenses="Unlicense"

RUN apt-get update \
    && apt-get install -y --no-install-recommends libssl3t64 libstdc++6 \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 gate \
    && useradd --uid 10001 --gid 10001 --no-create-home --home-dir /tmp \
        --no-log-init --shell /usr/sbin/nologin gate

WORKDIR /opt/boundary-gate
COPY --from=project / ./
COPY --from=build /opt/boundary-gate/target/release/boundary-gate /usr/local/bin/boundary-gate
COPY --from=build /tmp/gate-filter /usr/local/bin/gate-filter
ENV HOME=/tmp
USER 10001:10001
ENTRYPOINT ["gate-filter"]
