# syntax=docker/dockerfile:1

# The Cosmic Comics server, with its browser client. See SERVER.md.

FROM node:22-bookworm-slim AS node

FROM rust:1-bookworm AS build
# The AI panel model is read from a protobuf file.
RUN apt-get update && apt-get install -y --no-install-recommends protobuf-compiler
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
    && rustup target add wasm32-unknown-unknown
WORKDIR /src
COPY src/package.json src/package-lock.json ./
RUN npm ci --ignore-scripts --no-audit --no-fund
COPY src ./
# Lower it when the build runs out of memory: --build-arg JOBS=2
ARG JOBS=4
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/src-tauri/target \
    export CARGO_BUILD_JOBS="$JOBS" \
    && npm run build:web \
    && cd src-tauri \
    && cargo build --release --locked --package cosmic-server \
    && strip -o /usr/local/bin/cosmic-server target/release/cosmic-server

# Draws PDF pages. The version is fixed, and checked against its fingerprint.
FROM debian:bookworm-slim AS pdfium
ARG TARGETARCH
ARG PDFIUM=8218
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl
RUN set -eu; \
    case "$TARGETARCH" in \
      amd64) arch=x64; sum=56a043d7a70a28d990a6dad6a72c84f7587d41c5ed763c830da58e06e3fcbc3b ;; \
      arm64) arch=arm64; sum=5acb4dcb2110d5e9fbaea2c8ce2b604418e3ad3a2ca56802a880ae47856d3f4a ;; \
      *) echo "No PDFium for $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    curl -fsSL -o /tmp/pdfium.tgz "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F$PDFIUM/pdfium-linux-$arch.tgz"; \
    echo "$sum  /tmp/pdfium.tgz" | sha256sum -c -; \
    mkdir /pdfium; \
    tar -xzf /tmp/pdfium.tgz -C /pdfium --strip-components=1 lib/libpdfium.so

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libssl3 libstdc++6 \
        tesseract-ocr tesseract-ocr-eng tesseract-ocr-fra tesseract-ocr-deu \
        tesseract-ocr-spa tesseract-ocr-ita tesseract-ocr-por tesseract-ocr-nld \
        tesseract-ocr-pol tesseract-ocr-rus tesseract-ocr-jpn tesseract-ocr-jpn-vert \
        tesseract-ocr-kor tesseract-ocr-chi-sim tesseract-ocr-chi-tra \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 --user-group --no-create-home cosmic \
    && install -d -o cosmic -g cosmic /data
COPY --from=pdfium /pdfium /usr/local/lib/pdfium
COPY --from=build /usr/local/bin/cosmic-server /usr/local/bin/cosmic-server
COPY --from=build /src/dist-web /usr/share/cosmic-comics/web
ENV COSMIC_DATA_DIR=/data \
    COSMIC_WEB_DIR=/usr/share/cosmic-comics/web \
    COSMIC_PDFIUM_DIR=/usr/local/lib/pdfium
USER cosmic
VOLUME /data
EXPOSE 5577
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s CMD ["cosmic-server", "healthcheck"]
ENTRYPOINT ["cosmic-server"]
