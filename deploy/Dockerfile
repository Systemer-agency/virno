# The server of virno: one binary, ledgerd, with the web client and the help inside it. Beside it
# virno-demo, the server of the website's try-out (hosting/demo), and virno-pay, the monthly payment
# (hosting/billing), which compose.yml starts apart. `ledgerd` of the image is virno-hosted: the same
# program, which also closes the databases virno-pay names.
#
#   docker build -f deploy/Dockerfile .        (from the root of the repository)
#
# The build takes about half an hour on four cores and several gigabytes of memory. The server does
# not have to do it: .github/workflows/image.yml builds the same image on GitHub (deploy/README.md).

# the full image, not `slim`: it has curl, git, make, unzip and xz, which Flutter needs
FROM rust:1.99.1-trixie AS build
# libclang: the bindings of SQLite are generated during the build
RUN apt-get update \
 && apt-get install -y --no-install-recommends libclang-dev \
 && rm -rf /var/lib/apt/lists/*
# The versions of .github/workflows/ci.yml.
ARG FLUTTER_VERSION=3.47.7
ARG FLUTTER_SHA256=af7455f540df951184c7953fbe3cf884766e7541dacf8571f9f582db03dd6230
RUN curl -fsSL -o /tmp/flutter.tar.xz \
      "https://storage.googleapis.com/flutter_infra_release/releases/stable/linux/flutter_linux_${FLUTTER_VERSION}-stable.tar.xz" \
 && echo "$FLUTTER_SHA256  /tmp/flutter.tar.xz" | sha256sum -c - \
 && tar -xJf /tmp/flutter.tar.xz -C /opt --no-same-owner \
 && rm /tmp/flutter.tar.xz \
 && git config --global --add safe.directory /opt/flutter
ENV PATH="/opt/flutter/bin:$PATH"
WORKDIR /src
COPY . .
# The mark `ledgerd --version` and «Про програму» show: the commit the image is built from.
ARG VIRNO_BUILD=docker
RUN flutter config --no-analytics >/dev/null \
 && OBLIK_BUILD="$VIRNO_BUILD" make build BUILD_MARK="$VIRNO_BUILD" \
 && OBLIK_BUILD="$VIRNO_BUILD" make build-demo \
 && OBLIK_BUILD="$VIRNO_BUILD" make build-hosted \
 && install -D target/release/virno-hosted /out/ledgerd \
 && install -D target/release/virno-demo /out/virno-demo \
 && install -D target/release/virno-pay /out/virno-pay \
 && mkdir /out/data /out/pay /out/access

# No shell and no package manager: `ledgerd health` is the health check, `ledgerd migrate` and
# `ledgerd server` are the service commands (docker compose exec virno ledgerd …).
FROM gcr.io/distroless/cc-debian13:nonroot
LABEL org.opencontainers.image.source=https://github.com/Systemer-agency/virno \
      org.opencontainers.image.licenses=AGPL-3.0-only
COPY --from=build /out/ledgerd /usr/bin/ledgerd
COPY --from=build /out/virno-demo /usr/bin/virno-demo
COPY --from=build /out/virno-pay /usr/bin/virno-pay
COPY engine/crates/engine/testdata/ua-classifiers-test.oblikdata /usr/share/virno-demo/
# Whoever gets the image gets the licence and the notices with it (AGPL-3.0, sections 4 and 6).
COPY LICENSE NOTICE THIRD-PARTY.md /usr/share/doc/virno/
COPY LICENSES /usr/share/doc/virno/LICENSES
COPY --from=build --chown=nonroot:nonroot /out/data /data
# the volumes of virno-pay take their owner from here
COPY --from=build --chown=nonroot:nonroot /out/pay /pay
COPY --from=build --chown=nonroot:nonroot /out/access /access
ENV OBLIK_DATA_DIR=/data OBLIK_ADDR=0.0.0.0:8080 OBLIK_LOG_FORMAT=json
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=6s --start-period=60s --start-interval=2s \
  CMD ["/usr/bin/ledgerd", "health"]
ENTRYPOINT ["/usr/bin/ledgerd"]
CMD ["serve"]
