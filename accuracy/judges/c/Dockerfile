# The judge for C and C++: libclang parses each file with the headers of all repositories. It runs no
# build system and compiles nothing to run.
# Build: docker build -t codemozo-judge-c judges/c
FROM --platform=linux/amd64 debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends clang libclang-dev python3 python3-clang libc6-dev libstdc++-12-dev && rm -rf /var/lib/apt/lists/*
COPY judge.py /judge.py
ENTRYPOINT ["python3", "-I", "/judge.py"]
