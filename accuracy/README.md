# Measuring CodeMozo

This folder holds what made the numbers in [docs/accuracy.md](../docs/accuracy.md): the list of public
repositories, a judge for each language, a script that builds the maps of CodeMozo, Graphify and
codebase-memory-mcp (CBM), and the scorers. With it you can measure one language again, or a new one.

## Safety rules

Code that you download is data. These rules keep it that way.

- **Never build or run downloaded code.** Do not install its dependencies, run its build, its tests or its
  scripts. No judge here does: each one only parses and type-checks.
- **No network, code read-only.** Every judge and every tool runs in a container started with
  `--network none`, with the code mounted read-only (`:ro`). Only these steps use the network: building the
  images, installing sqlglot, `fetch.sh`, and the `fetch` step of the Rust judge, which downloads crates and
  builds nothing.
- **Python runs with `-I`.** Then no file in the downloaded code can take the place of a module that a
  script imports.
- **Keep the code outside this repository**, so that nothing downloaded is ever committed. The examples use
  `W=$HOME/codemozo-accuracy`.
- Keep the settings that stop a judge from running code. Each Dockerfile says which ones it has: the Rust
  judge turns off build scripts and proc macros, the Java judge turns off annotation processors, and npm
  and Composer install the judges' own tools with their scripts off.

## What is here

| File | What it is for |
|---|---|
| `corpus.txt` | The public repositories that were measured: `<corpus folder> owner/repo [commit]` |
| `fetch.sh` | Downloads repositories, without git history, into one corpus folder |
| `judges/<language>/` | The judge of each language: its source and its Dockerfile |
| `maps.sh` | Builds the maps of the three tools for one corpus folder, in a container with no network |
| `tools/Dockerfile` | The image with the three tools: CodeMozo from this repository, Graphify 0.9.130, CBM 0.13.0 |
| `maps_more.sh` | Builds the maps of the two other tools of the second run, CodeGraph and GitNexus, the same way |
| `tools/more.Dockerfile` | The image with those two: CodeGraph 1.6.7 and GitNexus 1.6.12 |
| `gn_export.py` | Writes GitNexus's links as lines of text; `maps_more.sh` runs it inside the container |
| `score.py` | Scores every tool whose map is there against a judge's answers |
| `python_score.py` | Scores them in Python code, with Python's parser for imports and Jedi for calls |
| `rules_score.py` | Scores the languages that have no judge that knows types, by rules on the code itself |
| `columns_judge.py` | Judges CodeMozo's links from SQL to columns, with sqlglot |
| `import_answers.py` | Makes the right answers for Python imports, with Python's own parser |
| `second_opinion.py` | Asks Jedi where CodeMozo's Python calls go, to find the places worth checking by hand |

`import_answers.py` and `second_opinion.py` measure CodeMozo alone. Their first lines say how to run them.

## Measure one language

This is Go. The other languages differ only in the judge's arguments, listed below.

```sh
cd accuracy
W=$HOME/codemozo-accuracy

# 1. Fetch the repositories of the Go corpus
./fetch.sh $W/corpus/go $(awk '$1 == "go" { print $2 ($3 ? "@" $3 : "") }' corpus.txt)

# 2. Judge: what Go's own type checker says each name means
docker build -t codemozo-judge-go judges/go
mkdir -p $W/judged/go
docker run --rm --network none -v $W/corpus/go:/corpus:ro -v $W/judged/go:/out codemozo-judge-go /corpus /out

# 3. Maps of the three tools. Build the image from the top folder of the repository.
(cd .. && docker build -f accuracy/tools/Dockerfile -t codemozo-accuracy-tools .)
./maps.sh $W/corpus/go $W/results/go

# 4. Score
python3 -I score.py $W/judged/go $W/results/go
```

`score.py` reads only the judge's answers and the maps, never the code. Its first lines list the options,
such as `SHOW=10` to print some wrong and missed links of each tool.

`maps.sh` uses the CodeMozo built into the image. To measure another build, give a CodeMozo program built for
Linux in `CODEMOZO`: `CODEMOZO=/path/to/codemozo ./maps.sh ...`. The image is built for the machine you build it
on, so on an ARM computer the program must be built for ARM Linux too.

**The two other tools of the second run.** CodeGraph and GitNexus have their own image and their own
script. Run it after step 3, and score again: `score.py` reads their maps when they are in the results folder.

```sh
docker build -f tools/more.Dockerfile -t codemozo-accuracy-tools-more tools
./maps_more.sh $W/corpus/go $W/results/go
python3 -I score.py $W/judged/go $W/results/go
```

GitNexus is under the PolyForm Noncommercial licence: the image installs it only to measure it. For these
two tools the scorer counts what they found. Their wrong links are printed too, but they were not checked by
hand as the other three tools' were.

### The judges

Each judge has its own image: `docker build -t codemozo-judge-<folder> judges/<folder>`. Run it as in step 2,
with these arguments after the image name.

| Judge | Corpus folders | Arguments | Notes |
|---|---|---|---|
| `apex` | apex | `/corpus /out <group> ...` | Add `--tmpfs /work`. See below for the groups. |
| `c` | c, cpp | `/corpus /out c` or `/corpus /out cpp` | Options below. |
| `cs` | cs | `/corpus /out` | |
| `dart` | dart | `/corpus /out` | Finds the packages by their `pubspec.yaml`. One outside the corpus is not found. |
| `go` | go | `/corpus /out` | |
| `groovy` | groovy | `/corpus /out` | Reads the Java files beside the Groovy ones with Groovy's own parser. |
| `java` | java | `/corpus /out` | |
| `kotlin` | kotlin | `/corpus /out` | Reads the Java files beside the Kotlin ones. Writes `twins.tsv` too. |
| `objc` | objc | `/corpus /out` | Needs Apple's SDK; see below. Run `judges/objc/prepare.sh <corpus>` after fetching. |
| `pb` | pb | `/corpus /out` | Reads `.pbl` libraries with its own reader, `pbl.py`. |
| `php` | php | `/corpus /out` | The code must be at `/corpus`. |
| `ruby` | ruby | `/corpus /out` | Keeps Sorbet's answers in `/out/answers.json`. Delete it to ask Sorbet again. |
| `rust` | rust | see below | Two steps. |
| `scala` | scala | `/corpus /out` | Scala 2.13. Run `judges/scala/prepare.sh <corpus>` after fetching. |
| `swift` | swift | `/corpus /out /work` | Add `--tmpfs /work:size=4g,exec`. `JOBS=n` sets how many files are checked at once. |
| `lua` | lua | `/corpus /out /work` | Add `--tmpfs /work:size=2g`. LuaLS finds a module from the top of a repository and its folders `lua`, `src` and `lib`. |
| `ts` | ts, js | `/corpus /out` | The same judge for TypeScript and JavaScript. |
| `python` | python | see below | Jedi. |

The Java, Kotlin, Groovy and PHP judges need 6 to 10 GB of memory. Give Docker enough.

**Apex groups.** Salesforce code is deployed in groups of packages. Each `<group>` argument is
`repo,repo|repo,repo`: first the repositories deployed together, then those whose uses are judged in that
group. For example, `fflib-apex-mocks,fflib-apex-common|fflib-apex-common` judges fflib-apex-common with the
mocks it needs. Give every repository once after the `|`. apex-ls reads each group in a copy under `/work`.

**C and C++ options**, as environment variables (`-e NAME=value`):

- `DEFINES`: the settings that the projects' own builds give, as `-DLEVELDB_PLATFORM_POSIX`.
- `CMAKE_ON`: the CMake options to turn on in headers made from `.h.in` templates. All others are off.
- `JOBS`: how many files are parsed at once (6).

A header that a build would write is taken from its prebuilt copy (`.h.prebuilt`) when the repository has one.

**Scala.** The judge types the code with the Scala 2.13 compiler, up to its typer, with macros not
expanded. A repository often keeps code for other Scala versions and platforms in folders as `src-3` or
`src-js`. `judges/scala/prepare.sh` deletes those folders, so that each class is defined once. The judge
leaves out the files that the compiler cannot read or that define a class twice, and says which.

**Objective-C.** The judge parses each `.m` file with libclang, for iOS, and again for macOS when it has
many errors for iOS. It needs the headers of Apple's SDKs, which are not in the image. On a Mac with Xcode,
copy them to a folder that Docker can read, as `$W/sdk`, and mount it read-only. XCTest is only needed for
the tests.

```sh
mkdir -p $W/sdk/ios-tests $W/sdk/mac-tests
ditto "$(xcrun --sdk iphoneos --show-sdk-path)" $W/sdk/ios
ditto "$(xcrun --sdk macosx --show-sdk-path)" $W/sdk/mac
ditto "$(xcrun --sdk iphoneos --show-sdk-platform-path)/Developer/Library/Frameworks/XCTest.framework" $W/sdk/ios-tests/XCTest.framework
ditto "$(xcrun --sdk macosx --show-sdk-platform-path)/Developer/Library/Frameworks/XCTest.framework" $W/sdk/mac-tests/XCTest.framework
docker run --rm --network none -v $W/corpus/objc:/corpus:ro -v $W/sdk:/sdk:ro -v $W/judged/objc:/out codemozo-judge-objc /corpus /out
```

A framework puts its headers in one folder, so `#import <CocoaAsyncSocket/GCDAsyncSocket.h>` is read as the
header `GCDAsyncSocket.h` of the repository CocoaAsyncSocket, and `@import Kit;` as `#import <Kit/Kit.h>`.

**Rust.** rust-analyzer needs the crates that the code depends on. The first step downloads them, with
network. It only downloads; nothing is built or run. The second step runs with no network.

```sh
docker build -t codemozo-judge-rust judges/rust
mkdir -p $W/cargo $W/judged/rust
docker run --rm -v $W/corpus/rust:/corpus:ro -v $W/cargo:/cargo --tmpfs /work:size=4g codemozo-judge-rust fetch
docker run --rm --network none -v $W/corpus/rust:/corpus:ro -v $W/cargo:/cargo -v $W/judged/rust:/out \
  --tmpfs /work:size=4g codemozo-judge-rust
```

**Python.** The judge is Jedi, in `judges/python`, and `python_score.py` scores the tools with it. The
imports are judged by Python's own parser, through `import_answers.py`:

```sh
docker build -t codemozo-judge-python judges/python
docker run --rm --network none -v $W/corpus/python:/corpus:ro -v $W/results/python:/results \
  -v "$PWD:/kit:ro" codemozo-judge-python sh -c \
  "python -I /kit/import_answers.py /corpus > /results/imports.json && python -I /kit/python_score.py /corpus /results 6000"
```

With many cores and all five tools, the container can run out of memory while Jedi is asked, and then it
stops without a word. Give it fewer processes: add `-e WORKERS=4` to the `docker run` line.

`second_opinion.py` asks Jedi about CodeMozo's calls alone, to find places worth checking by hand.

## The judge's answers

A judge writes three files of tab-separated lines, with no header line. A file is named by its path from the
corpus folder, so it starts with the repository's folder, as `gson/gson/src/main/java/com/google/gson/Gson.java`.
Lines count from 1.

**defs.tsv**: every definition, in 6 columns.

| Column | What it holds |
|---|---|
| file | The file of the definition. |
| name | Its name inside the file, with the names around it: `Gson.toJson`. A constructor that the compiler adds is `Gson.constructor`. |
| kind | `function`, `class`, `field`, `property`, `member`, or another kind, as `interface`, `enum`, `type`, `constant`, `variable`. |
| line | The line of its name. |
| start | Its first line, with the attributes, decorators or comments above it. |
| end | Its last line. |

`score.py` uses the kinds this way: the lines of a `function` tell which outermost function a use is in, a
link to a `class` counts for its constructor, and `field`, `property` and `member` are counted as fields. A
tool may start a definition at any line from `start` to `line`.

**refs.tsv**: every use of a name, in 7 columns.

| Column | What it holds |
|---|---|
| file | The file of the use. |
| line | The line of the use. |
| column | Its column. `score.py` does not read it. |
| name | The name as written at the use: `toJson`. |
| kind | `call`, `new`, `import`, `ref` (a read or write of a value) or `type`. |
| outer | The outermost function around the use, named as in defs.tsv. Empty at the top of a file. |
| meaning | What the name means. Several meanings are joined with `\|`. Empty when the judge does not know. |

A meaning is one of:

- `file::name`: a definition in the corpus, as written in defs.tsv.
- `~file::name`: that definition is right too, but a tool need not find it. It is not counted as missed.
- `outside`: code that is not in the corpus, as the standard library.
- `value`: a variable or a parameter, not a function or a class.

Write a line for every use the judge sees, also when it does not know the meaning. A tool's link is counted
wrong only when the judge names other meanings for every use of that name in that function. An empty meaning
makes it "judge does not know".

**bases.tsv**: each class and its parent class or interface, in 2 columns, both `file::name`. A link to the
same method of a parent or a child class counts as right.

**twins.tsv**, only if the language needs it: two declarations that are one API, in 2 columns, both
`file::name`. The Kotlin judge writes each `expect` declaration with its `actual` ones. A link to either
counts.

How `score.py` counts: a call is a `call` or `new` use. Calls from a function to itself are left out, and
so are calls from code outside tests to code in tests. A use is found when a tool links that function to that
definition. The uses **inside** a repository and **between** repositories are counted apart.

## Write a judge for a new language

1. Pick the language's compiler, or a tool built on it, that knows the types. A judge that guesses by name is
   no judge.
2. Use it to parse and type-check only. Turn off everything that could run the code: build scripts, macros,
   annotation processors, plugins and package installs. Say in the Dockerfile which settings do this.
3. Read the code from `/corpus`, one folder per repository, and write `defs.tsv`, `refs.tsv` and `bases.tsv`
   to `/out`, as above. Name definitions the way the language writes them, with dots between the names.
4. Write a Dockerfile in `judges/<language>/` that installs the judge at a fixed version. Building the image
   may use the network; running it must not.
5. Run it on a small corpus. Check some answers by hand, and look at what `score.py` prints with `SHOW=20`:
   a wrong link may be the judge's mistake.
6. Add the repositories to `corpus.txt`.

## Score a language without a judge

Some languages have no judge that knows types. For them `rules_score.py` decides each call link by rules on
the code itself: right, wrong, or unclear. Its first lines give the rules. Run it on the maps from `maps.sh`.
It reads the code as text, so run it in a container too:

```sh
docker run --rm --network none -v $W/corpus/sh-lua:/corpus:ro -v $W/results/sh-lua:/results:ro \
  -v "$PWD:/kit:ro" codemozo-judge-python python -I /kit/rules_score.py lua /corpus /results
```

The links it finds unclear are checked by hand:

1. Add `-e SHEET=/results/sheet.txt` (and mount `/results` writable). It writes a sample of each tool's
   unclear links, mixed, without the tools' names, each with the lines around it.
2. For each link, write a line in a labels file: the key after `##` in the sheet, a tab, and `right` or
   `wrong`.
3. Run again with `-e LABELS=/results/labels.txt`. **Wrong** is then an estimate: the links the rules found
   wrong, plus the share found wrong by hand times the links that stayed unclear.

## Columns in SQL

`columns_judge.py` checks CodeMozo's links from SQL to columns in the `.sql` files, with sqlglot 26.17.1, a
parser of SQL that CodeMozo does not use. Install sqlglot into a folder outside the code, then mount it:

```sh
pip install --target $W/sqlglot sqlglot==26.17.1
docker run --rm --network none -v $W/corpus/dbsql:/corpus:ro -v $W/results/dbsql:/results:ro \
  -v $W/sqlglot:/sqlglot:ro -e SQLGLOT_PATH=/sqlglot -v "$PWD:/kit:ro" \
  codemozo-judge-python python -I /kit/columns_judge.py /corpus /results/cz.db
```

## The corpus folders

`corpus.txt` names each corpus folder and its repositories. A few were prepared by hand after fetching, as its
comments say: the C++ repositories lost their bundled copies of other libraries, the sample databases lost
their SQL files of only data, and each Python folder held only the package's own code. For the database code
(`db`, `dbsql`, `models`), Graphify was run with its grammar for SQL: build the tools image with
`--build-arg GRAPHIFY_SQL=1` and give it to `maps.sh` in `TOOLS_IMAGE`.
