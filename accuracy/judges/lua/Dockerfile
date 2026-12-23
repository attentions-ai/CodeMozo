# The Lua judge: the Lua language server (LuaLS) says what each name means. judge.py finds each
# definition and each use with tree-sitter, asks LuaLS where each use is defined, and writes defs.tsv,
# refs.tsv and bases.tsv.
#
# LuaLS reads code and runs none of it. Its one way to run a file of the workspace is its plugin
# (`runtime.plugin`): judge.py turns it off, and it gives LuaLS a copy of only the `.lua` files of the
# corpus, so that no settings file of a repository (`.luarc.json`) can turn it on. Keep it so.
#
# Build: docker build -t codemozo-judge-lua judges/lua
# Run:   docker run --rm --network none -v $W/corpus/lua:/corpus:ro -v $W/judged/lua:/out \
#          --tmpfs /work:size=2g codemozo-judge-lua /corpus /out /work
FROM python:3.12.12-slim-bookworm
ARG TARGETARCH
ARG LUALS=3.19.4
RUN apt-get update && apt-get install -y --no-install-recommends curl ca-certificates && rm -rf /var/lib/apt/lists/*
RUN set -e; \
    case "$TARGETARCH" in \
      arm64) a=linux-arm64; sum=daf2d6378fb77f33276918503e2bef365c68f5b53961e0a6a66ae22657340e6d ;; \
      amd64) a=linux-x64; sum=a43117ea088ff99c5b312e57c2d491d5fe4d31c9014550778d95aee1e356a558 ;; \
      *) echo "no LuaLS for $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    curl -fsSL -o /tmp/luals.tar.gz "https://github.com/LuaLS/lua-language-server/releases/download/$LUALS/lua-language-server-$LUALS-$a.tar.gz"; \
    echo "$sum  /tmp/luals.tar.gz" | sha256sum -c -; \
    mkdir -p /opt/luals && tar xzf /tmp/luals.tar.gz -C /opt/luals && rm /tmp/luals.tar.gz
RUN pip install --no-cache-dir tree-sitter==0.25.2 tree-sitter-lua==0.5.0
COPY judge.py /judge/
ENTRYPOINT ["python3", "-I", "/judge/judge.py"]
