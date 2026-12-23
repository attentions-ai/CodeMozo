# The Go judge: go/types, from Go's standard library, type-checks the code from source. It builds and
# runs none of the code it reads, and needs no network.
# Build: docker build -t codemozo-judge-go judges/go
FROM golang:1
WORKDIR /judge
COPY Judge.go .
RUN go mod init judge && go vet . && go build -o /judge/judge .
ENTRYPOINT ["/judge/judge"]
