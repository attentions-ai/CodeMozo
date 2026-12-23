# The image with the three tools that maps.sh compares: CodeMozo, built from this repository,
# Graphify 0.9.130 from PyPI, and codebase-memory-mcp 0.13.0 from its GitHub release.
#
# Build it from the top folder of this repository, with the commit of CodeMozo you want to measure:
#   docker build -f accuracy/tools/Dockerfile -t codemozo-accuracy-tools .
# For the database code, Graphify was run with its optional grammar for SQL:
#   docker build -f accuracy/tools/Dockerfile --build-arg GRAPHIFY_SQL=1 -t codemozo-accuracy-tools-sql .
#
# The two base images are on the same Debian release, so that CodeMozo runs in the second one.

FROM rust:1-bookworm AS codemozo
WORKDIR /src
COPY . .
RUN cargo build --release --locked && cp target/release/codemozo /codemozo

FROM python:3.12-slim-bookworm
ARG GRAPHIFY=0.9.130
ARG CBM=0.13.0
ARG GRAPHIFY_SQL=
ARG TARGETARCH
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*
RUN pip install --no-cache-dir "graphifyy==${GRAPHIFY}" \
 && if [ -n "$GRAPHIFY_SQL" ]; then pip install --no-cache-dir --no-deps "tree-sitter-sql==0.3.13"; fi
# The static Linux build of codebase-memory-mcp, checked against the release's checksums.txt
RUN set -e; arch=${TARGETARCH:-$(dpkg --print-architecture)}; \
    name="codebase-memory-mcp-linux-${arch}-portable.tar.gz"; \
    base="https://github.com/DeusData/codebase-memory-mcp/releases/download/v${CBM}"; \
    mkdir /tmp/cbm && cd /tmp/cbm; \
    curl -fsSL -o "$name" "$base/$name"; curl -fsSL -o checksums.txt "$base/checksums.txt"; \
    grep -E "[ *]${name}\$" checksums.txt | sha256sum -c -; \
    tar xzf "$name"; \
    find . -type f -name codebase-memory-mcp -exec install -m 755 {} /usr/local/bin/codebase-memory-mcp \; ; \
    test -x /usr/local/bin/codebase-memory-mcp; \
    cd / && rm -rf /tmp/cbm
COPY --from=codemozo /codemozo /usr/local/bin/codemozo
RUN useradd -m u
USER u
