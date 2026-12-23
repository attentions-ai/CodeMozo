# The Swift judge: Swift's own compiler type-checks each module and writes an index of what each name
# means, and judge.py turns the index into defs.tsv, refs.tsv and bases.tsv.
#
# It builds no program and runs none of the code it reads. The compiler only type-checks
# (`-typecheck`, and `-emit-module` for the modules that others import) and parses (`-dump-parse`).
# It loads no macro of the code it reads. SwiftPM is not used, because it runs `Package.swift`:
# judge.py reads the manifest as text. Keep it so.
#
# Build: docker build -t codemozo-judge-swift judges/swift
# Run:   docker run --rm --network none -v $W/corpus/swift:/corpus:ro -v $W/judged/swift:/out \
#          --tmpfs /work:size=4g,exec codemozo-judge-swift /corpus /out /work
FROM swift:6.4.4@sha256:59c13ac6d7906b5e6ce9a8c2173c561ff8e21b9a0da3273a4953d880b3c89b1e
RUN apt-get update && apt-get install -y --no-install-recommends python3 && rm -rf /var/lib/apt/lists/*
COPY judge.py /judge/
ENTRYPOINT ["python3", "-I", "/judge/judge.py"]
