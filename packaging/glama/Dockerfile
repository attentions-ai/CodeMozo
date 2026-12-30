# Starts the MCP server of the latest release, for directories that try a server before they list it,
# as Glama does. To use CodeMozo, install it on your computer: it reads the code that is there.
FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

# The installer of the README. It checks the download against the checksums of the release.
RUN curl -fsSL https://raw.githubusercontent.com/attentions-ai/CodeMozo/main/install.sh | CODEMOZO_INSTALL=/usr/local/bin sh \
    && codemozo --version

RUN useradd --create-home codemozo && install -d -o codemozo /code
USER codemozo
WORKDIR /code

CMD ["codemozo", "mcp"]
