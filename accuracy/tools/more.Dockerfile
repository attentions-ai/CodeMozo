# The image with the two other tools of the second run, which maps_more.sh compares: CodeGraph 1.6.7
# and GitNexus 1.6.12, both from npm.
#
# Build it from the folder accuracy. It needs the network to build; maps_more.sh runs it with none.
#   docker build -f tools/more.Dockerfile -t codemozo-accuracy-tools-more tools
#
# GitNexus is under the PolyForm Noncommercial licence. It is installed here only to measure it.

FROM node:22-bookworm-slim
ARG CODEGRAPH=1.6.7
ARG GITNEXUS=1.6.12
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates sqlite3 python3 git && rm -rf /var/lib/apt/lists/*
RUN npm install -g --no-fund --no-audit "@colbymchenry/codegraph@${CODEGRAPH}" && npm cache clean --force
# GitNexus builds its tree-sitter grammars when it is installed, so it needs a compiler for that one step.
RUN apt-get update && apt-get install -y --no-install-recommends make g++ \
 && npm install -g --no-fund --no-audit "gitnexus@${GITNEXUS}" && npm cache clean --force \
 && rm -rf /root/.cache /root/.npm && apt-get purge -y make g++ && apt-get autoremove -y && rm -rf /var/lib/apt/lists/*
ENV CODEGRAPH_TELEMETRY=0 DO_NOT_TRACK=1
