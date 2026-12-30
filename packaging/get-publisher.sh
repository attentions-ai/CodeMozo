#!/bin/sh
# Downloads mcp-publisher, the program that publishes to the MCP Registry, and checks who built it.
# It needs cosign. The program is put in the working folder.
set -eu
version=v1.8.1
archive=mcp-publisher_linux_amd64.tar.gz
from="https://github.com/modelcontextprotocol/registry/releases/download/$version"
curl -fsSL -o "$archive" "$from/$archive"
curl -fsSL -o "$archive.sigstore.json" "$from/$archive.sigstore.json"
cosign verify-blob \
    --bundle "$archive.sigstore.json" \
    --certificate-identity "https://github.com/modelcontextprotocol/registry/.github/workflows/release.yml@refs/tags/$version" \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com \
    "$archive"
tar -xzf "$archive" mcp-publisher
rm "$archive" "$archive.sigstore.json"
