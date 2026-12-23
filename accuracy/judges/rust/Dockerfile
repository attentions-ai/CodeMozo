# The Rust judge: rust-analyzer writes a SCIP index of each repository, and judge.py turns the indexes
# into defs.tsv, refs.tsv and bases.tsv.
#
# /ra.json keeps rust-analyzer from running any code it reads: build scripts and proc macros are off,
# and so is `cargo check`. Keep these settings.
#
# Build: docker build -t codemozo-judge-rust judges/rust
FROM rust:1-slim
RUN rustup component add rust-analyzer rust-src
RUN printf '{"cargo":{"buildScripts":{"enable":false},"features":[]},"procMacro":{"enable":false},"checkOnSave":false}\n' > /ra.json
# Python, to run judge.py in the same image.
RUN apt-get update && apt-get install -y --no-install-recommends python3 && rm -rf /var/lib/apt/lists/*
COPY run.sh judge.py scip.py /judge/
ENTRYPOINT ["sh", "/judge/run.sh"]
