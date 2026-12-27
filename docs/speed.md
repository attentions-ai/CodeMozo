# Speed

How long `codemozo index` takes, and how big the map is, measured on public code.

## How it was measured

- **When.** 27 December 2026, with CodeMozo 0.1.5: the binary of the release, as the install script
  puts it.
- **The computer.** A MacBook Pro with an Apple M3 Max chip (14 cores) and 36 GB of memory, on
  macOS 14.3.
- **The code.** Two sets from the list in [`accuracy/corpus.txt`](../accuracy/corpus.txt): the 16 Go
  repositories, and every folder of the list read together as one: 41 folders, one for each language
  or kind of code. The code was a copy, so that a file could be changed.
- **A first run** starts with no map and no facts file.
- **Nothing changed** is `codemozo index` again, right after.
- **One file changed** is `codemozo index` again, after one function was added to one Go file.
- Each time is the middle one of three runs, on the clock, from `/usr/bin/time -p`.
- **Files** is the number that `codemozo status` gives: the files that CodeMozo read. A folder holds
  more files than that, as pictures and documents.

## What came out

| Code | Repositories | Files | First run | Nothing changed | One file changed | `codemozo.db` | `codemozo.db.facts` |
|---|---:|---:|---:|---:|---:|---:|---:|
| The 16 Go repositories | 16 | 1,037 | 0.7 s | 0.6 s | 0.6 s | 11 MB | 8 MB |
| All the public code | 41 folders | 46,805 | 70 s | 58 s | 59 s | 441 MB | 274 MB |

## How to read it

- A run after a change is not much faster than a first run. A file that did not change is not read
  again, which saves the reading. The links are still worked out again for all the code, and that is
  most of the time. [Issue 117](https://github.com/attentions-ai/CodeMozo/issues/117) is about that.
- All the public code read as one folder is the largest case that was measured. It is here to show
  how the time grows with the code.
- These are times of one computer. A slower one takes longer.

## To measure it again

Download the code as [`accuracy/README.md`](../accuracy/README.md) says, into a folder outside this
repository. Then, for one corpus folder such as `go`:

```bash
cp -R "$W/corpus/go" "$W/speed-go"            # a copy, so that a file can be changed
mkdir "$W/speed-map" && cd "$W/speed-map"

time codemozo index "$W/speed-go"             # a first run
time codemozo index "$W/speed-go"             # nothing changed
printf '\nfunc timingProbe() {}\n' >> "$W/speed-go/cobra/command.go"
time codemozo index "$W/speed-go"             # one file changed

ls -l codemozo.db codemozo.db.facts           # the sizes
codemozo status                               # the files that were read
```

For a first run again, delete `codemozo.db` and `codemozo.db.facts` first.
