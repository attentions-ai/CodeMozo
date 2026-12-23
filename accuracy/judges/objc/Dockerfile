# The judge for Objective-C: libclang parses each .m file with the headers of all repositories and of
# Apple's SDK, which is not in the image: mount it from Xcode, as accuracy/README.md shows. It runs no
# build system and compiles nothing to run.
# Build: docker build -t codemozo-judge-objc judges/objc
FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends python3 python3-clang-19 libclang1-19 libclang-common-19-dev \
    && rm -rf /var/lib/apt/lists/*
COPY judge.py /judge.py
ENTRYPOINT ["python3", "-I", "/judge.py"]
