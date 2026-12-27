# Accuracy

How many of the real uses CodeMozo links, and how many of its links are wrong, measured on public code. The same
measurement was run on two other tools that map code, [Graphify](https://github.com/Graphify-Labs/graphify) and
[codebase-memory-mcp](https://github.com/DeusData/codebase-memory-mcp) (CBM below).

## How it was measured

- **When.** December 2026, with CodeMozo 0.1.0 (commit `7274100`), Graphify 0.9.130 and codebase-memory-mcp 0.13.0.
- **What.** 193 public repositories in 31 languages, listed [at the end](#the-repositories). The repositories of a
  language are read together, as one folder. Graphify and CBM can also read each repository alone and then join the
  maps, but that found no links between repositories, so their one-folder result is shown.
- **The right answers** come from a judge for each language: its compiler or a tool built on it, which knows the
  types and so is not fooled by two things with the same name. No tool and no judge ran the code.
- **Found** is the share of the uses the judge names that a tool links to the right definition.
- **Wrong** is the share of a tool's links, among those the judge can decide, that point somewhere else. It is
  counted on a sample of each tool's links.
- **Inside** a repository and **between** repositories are counted apart, because finding what breaks in other
  repositories is what CodeMozo is for.
- One scorer reads the output of all three tools. Graphify and CBM start a method at its first line, which can be
  an attribute or a comment above it, and the scorer allows for that, so they are not marked down for it.

| Language | Repositories | Judge |
|---|---:|---|
| Python | 12 | Jedi, on 6,000 call sites picked at random |
| TypeScript | 19 | The TypeScript compiler |
| JavaScript | 20 | The TypeScript compiler |
| C# | 7 | Roslyn, the C# compiler |
| Java | 7 | javac, the Java compiler |
| Kotlin | 7 | The Kotlin compiler 2.1.21, with the Java sources |
| PHP | 16 | PHPStan, with a rule that names each call's target |
| Apex | 8 | apex-ls 6.4.0, Salesforce's own language server |
| Go | 16 | go/types, from Go's standard library |
| Rust | 7 | rust-analyzer |
| Ruby | 16 | Sorbet |
| C | 9 | libclang |
| C++ | 7 | libclang |
| PowerBuilder | 8 | A resolver written only for this test, with its own reader of `.pbl` libraries. It shares no code with CodeMozo. |

## Calls

Each cell is CodeMozo / Graphify / CBM.

| Language | Uses inside | Found inside | Uses between | Found between | Wrong inside | Wrong between |
|---|---:|---|---:|---|---|---|
| Python | 2,770 | 97.5 / 83.1 / 84.3 | 129 | 94.6 / 36.4 / 60.5 | 0.3% / 0.9% / 2.5% | 0 / 0 / 56.3% |
| TypeScript | 13,698 | 96.0 / 64.0 / 78.2 | 3,749 | 88.7 / 18.3 / 41.7 | 0.2% / 0.4% / 3.6% | 0.2% / 2 of 2 / 8.0% |
| JavaScript | 750 | 93.7 / 57.1 / 69.1 | 78 | 64.1 / 0 / 21.8 | 0.1% / 2.8% / 3.6% | 0 / - / 59.1% |
| C# | 5,522 | 96.5 / 52.0 / 53.5 | 101 | 100 / 1.0 / 5.0 | under 0.1% / 2.8% / 10.4% | 0 / 4 of 5 / 87.5% |
| Java | 63,431 | 98.1 / 73.7 / 77.7 | 398 | 98.7 / 64.6 / 79.9 | 0.1% / 0.4% / 10.1% | 0 of 17 / 51.7% / 86.3% |
| Kotlin | 39,513 | 95.2 / 30.6 / 53.7 | 2,727 | 95.0 / 6.9 / 47.2 | 0.3% / 10.8% / 31.4% | 0 / 52.9% / 55.4% |
| PHP | 5,614 | 97.8 / 73.7 / 80.6 | 884 | 95.5 / 47.6 / 30.5 | 0.1% / 5.0% / 5.7% | 0.5% / 15.2% / 56.7% |
| Apex | 13,955 | 99.7 / 0 / 69.7 | 309 | 99.0 / 0 / 49.2 | 0 / - / 7.4% | 0 / - / 23.2% |
| Go | 17,143 | 98.9 / 57.0 / 89.8 | 1,324 | 99.5 / 22.7 / 86.5 | 0.1% / 0.1% / 4.2% | 0 / 1.8% / 37.9% |
| Rust | 20,812 | 94.7 / 36.6 / 66.0 | 521 | 91.9 / 0.2 / 46.3 | 0.1% / 13.2% / 20.5% | 1.6% / 3 of 4 / 75.1% |
| Ruby | 6,013 | 96.2 / 34.0 / 57.2 | 261 | 94.6 / 8.8 / 46.4 | 0.2% / 5.9% / 14.8% | 0 / 61.0% / 86.5% |
| C | 8,144 | 94.3 / 77.1 / 77.6 | 45 | 86.7 / 2.2 / 11.1 | 0.2% / 0 / 0.8% | 0 / 0 of 1 / 0 of 2 |
| C++ | 6,282 | 85.5 / 28.2 / 47.2 | 93 | 89.2 / 0 / 1.1 | 2.3% / 5.2% / 5.0% | 0 / 4 of 4 / 5 of 6 |
| PowerBuilder | 49,458 | 99.7 / 0 / 0 | 0 | - | 0 / - / - | - / - / - |

A dash means there was nothing to count: the tool made no such links, or no calls go between the PowerBuilder
repositories. A sample of fewer than 20 links is shown as a count. Graphify and CBM read no PowerBuilder, and Graphify
reads Apex only as text.

Over all 14 languages, the judged links between repositories that were wrong: CodeMozo 5 of 2,342, Graphify 190 of 737, CBM 1,408 of 2,530.

## Fields

Reads and writes of the fields and properties of a class, where the judge names them. Each cell is CodeMozo /
Graphify / CBM.

| Language | Found inside | Found between | Wrong |
|---|---|---|---|
| C# | 91.0 / 0.1 / 48.5 | 93.6 / 0 / 34.6 | 0.1% / 63.2% / 43.8% |
| Java | 97.0 / 0 / 60.8 | 84.7 / 0 / 29.2 | 0 / 92.7% / 39.3% |
| Kotlin | 88.8 / 0 / 44.6 | 63.8 / 0 / 21.9 | 0.2% / 1 of 1 / 33.0% |
| Go | 91.9 / 0 / 42.0 | 84.1 / 0 / 24.5 | 0 / - / 22.2% |
| Rust | 97.5 / 0 / 38.6 | 94.3 / 0 / 54.3 | 0.6% / - / 39.3% |

## Imports

Imports of a function or class, where the judge names them. Each cell is CodeMozo / Graphify / CBM.

| Language | Found inside | Found between |
|---|---|---|
| Python | 100 / 99.3 / 92.7 | 100 / 52.7 / 88.2 |
| TypeScript | 99.7 / 99.4 / 61.6 | 94.1 / 22.3 / 66.6 |
| Java | 100 / 97.0 / 38.4 | 100 / 94.9 / 24.1 |
| Kotlin | 89.3 / 51.4 / 70.6 | 96.2 / 25.4 / 75.9 |
| PHP | 100 / 100 / 94.4 | 99.5 / 100 / 84.1 |
| Rust | 97.8 / 75.0 / 85.7 | 99.2 / 56.5 / 77.1 |

Graphify finds two more PHP imports between repositories than CodeMozo does.

## Languages without a judge that knows types

These 17 languages have no judge that knows types, so a rule decides each link where the code gives one clear
answer. The links it could not decide were sampled, about 20 of CodeMozo's and 8 of each other tool's per language,
and checked by hand without knowing which tool made them: 516 links. **Wrong** is an estimate: the links the rule
found wrong, plus the share found wrong by hand times the links the rule could not decide. A 0 means that none of the
checked links was wrong.

**All** counts the calls that leave the file too. Each cell is CodeMozo / Graphify / CBM.

| Language | Found inside | Found, all | Wrong |
|---|---|---|---|
| Swift | 93.3 / 68.7 / 76.4 | 74.5 / 44.0 / 80.4 | 0 / 9.7% / 25.8% |
| Scala | 96.7 / 30.6 / 40.6 | 94.0 / 24.4 / 45.1 | 2.7% / 14.9% / 22.5% |
| Lua | 99.1 / 18.3 / 35.4 | 98.4 / 11.7 / 47.7 | 0 / 0.5% / 32.3% |
| Elixir | 98.8 / 40.9 / 43.4 | 98.2 / 39.4 / 34.4 | 0 / 12.8% / 33.0% |
| Haskell | 97.8 / - / 71.8 | 97.8 / - / 71.6 | 0 / - / 0 |
| OCaml | 99.8 / - / 55.5 | 99.3 / - / 38.0 | 1.3% / - / 20.9% |
| Bash | 100 / 39.9 / 40.0 | 99.9 / 39.9 / 40.0 | 0 / 0 / 18.9% |
| R | 97.9 / - / 78.5 | 92.7 / - / 79.7 | 0 / - / 11.6% |
| PowerShell | 98.7 / 38.2 / 48.3 | 97.6 / 38.9 / 48.5 | 0 / 13.0% / 8.5% |
| Dart | 95.8 / - / 50.2 | 95.8 / - / 47.7 | 0 / - / 18.1% |
| Zig | 93.4 / 23.2 / 50.8 | 82.5 / 18.2 / 59.0 | 0 / 14.8% / 28.3% |
| Erlang | 99.7 / - / 79.1 | 99.8 / - / 48.8 | 0 / - / 16.7% |
| Elm | 96.6 / - / 72.9 | 81.0 / - / 62.5 | 0 / - / 15.8% |
| Groovy | 94.2 / 15.6 / 56.8 | 78.9 / 15.8 / 66.4 | 0.6% / 41.7% / 55.5% |
| Julia | 95.7 / 35.9 / 25.8 | 95.7 / 35.1 / 25.6 | 4.3% / 17.0% / 18.9% |
| Objective-C | 90.1 / 53.5 / 68.8 | 90.8 / 53.6 / 70.2 | 0 / 38.9% / 17.6% |
| F# | 98.2 / - / 59.2 | 97.4 / - / 56.4 | 0 / - / 6.7% |

When this was measured, CodeMozo read all 17 at its lighter depth: definitions, imports, and calls in the same
file or through an import. Seven of them have full readers since then: Swift, Scala, Lua, Elixir, Dart, Groovy and
Objective-C. Their numbers above are from before that, and have not been measured again in this way.

Graphify reads none of Haskell, OCaml, R, Dart, Erlang, Elm and F#. In Swift CBM links more of all calls than
CodeMozo, but about a quarter of its Swift links are wrong.

## Databases

Links from SQL to the table it uses, and from a foreign key to the table it points to.

- **The judge** is a checker written only for this test. It reads SQL with [sqlglot](https://github.com/tobymao/sqlglot),
  a parser of SQL that CodeMozo does not use, Python with Python's own parser, and the strings and model annotations of
  C#, Java and TypeScript with a scanner of its own. It shares no code with CodeMozo. It follows the same rules for
  which table a name means, given in [the design](design.md#databases), so it checks the reading, not the rules.
- **The code**, listed [at the end](#the-repositories):
  - **CKAN**: CKAN and nine of its extensions, with the FastAPI full-stack template. Python with SQLAlchemy and
    Alembic, and SQL files.
  - **Sample databases**: pagila, and sakila written for many database systems. SQL files over 200 KB, which hold
    only rows of data, were left out.
  - **Models**: TypeORM, djangoproject.com, eShopOnWeb, Spring PetClinic and the NestJS RealWorld example. Models
    in TypeScript, Django, Entity Framework and JPA.
- **Found** counts the uses the judge names. CBM keeps no line for its table links, so all three
  tools are also counted by file and table: a tool finds a use when it links that file to that table.

Each cell is CodeMozo / Graphify / CBM. Graphify was run with its optional grammar for SQL.

| Code | Uses | Found at the line | Found by file and table |
|---|---:|---|---|
| CKAN | 938 | 100 / 0.1 / - | 100 / 0.3 / 0.3 |
| Sample databases | 704 | 99.1 / 10.5 / - | 100 / 17.2 / 88.2 |
| Models | 474 | 100 / 1.1 / - | 100 / 9.4 / 24.5 |

- **Between repositories.** In CKAN, 47 uses go from an extension to a table that CKAN defines. CodeMozo links all
  of them to that table.
- **Wrong.** The judge cannot read every statement, such as SQL written for one database system only, so it cannot
  decide all of CodeMozo's links. Those it could not decide were checked by hand: all 32 in CKAN, and 30 in the
  sample databases and 25 in the models code, picked at random. None was wrong.
- **Missed.** The 6 uses CodeMozo misses are `CREATE TABLE ... PARTITION OF payment` in pagila: the grammar of SQL
  that CodeMozo uses drops the name of the parent table.
- **Only SQL files.** Graphify and CBM linked tables only from `.sql` files here, not from SQL in the code or from
  model classes.

### Columns

Links from SQL to the column it names, in a table that `CREATE TABLE`, a migration or a model defines.

- **The judge** reads the `.sql` files of the sample databases with sqlglot, takes the columns of each table from
  `CREATE TABLE`, and asks sqlglot's scopes which table each column of a query is in. It names 728 uses of a
  column of a known table.
- **Found.** CodeMozo links 644 of them (88.5%) to the right column at their line. All 84 it misses are in one
  file, the yugabytedb schema of sakila, which writes the key of each table before its columns. The grammar of
  SQL that CodeMozo uses loses the columns after it.
- **Wrong.** The judge could decide 677 of CodeMozo's 1,343 column links there. None was wrong. The rest are in
  statements it cannot read, such as stored procedures.
- **Checked by hand.** Of 80 column links picked at random in CKAN and in the models code, 3 were wrong: a
  subquery that read a temporary table made by `CREATE TABLE ... AS`, and two queries linked to every model of
  one table when the file imports only one. Both rules are now fixed, and the invented tests hold both cases.
- **Graphify and CBM** do not link columns.
- **Web pages.** No public repository we found calls a FastAPI service from TypeScript without a generated
  client, so web calls from pages and the fields of answers are measured only on the invented tests.

## A second run, with five tools

The table in the README comes from a second run, on 22 December 2026, with CodeMozo at commit `16dabeb`. It
added two more tools that map code: [CodeGraph](https://github.com/colbymchenry/codegraph) 1.6.7 and
[GitNexus](https://github.com/abhigyanpatwari/GitNexus) 1.6.12. The judges, the scorer and the list of
repositories are the same as above. Each tool read the repositories of a language as one folder, in a container
with no network.

This run counts the calls that each tool found, inside a repository and between repositories. It does not count
wrong links for the two new tools. Each cell is found inside / found between.

| Language | CodeMozo | CodeGraph | CBM | GitNexus | Graphify |
|---|---|---|---|---|---|
| Go | 98.9 / 99.5 | 97.2 / 86.6 | 89.8 / 86.5 | 72.0 / 35.6 | 56.9 / 22.7 |
| Java | 98.1 / 98.7 | 85.7 / 86.2 | 79.7 / 78.2 | 64.6 / 53.6 | 73.5 / 64.7 |
| TypeScript | 96.0 / 88.7 | 86.3 / 13.0 | 78.2 / 41.7 | 83.0 / 58.2 | 64.0 / 18.3 |
| PHP | 97.6 / 95.5 | 84.3 / 68.8 | 80.7 / 30.5 | 86.5 / 65.0 | 73.7 / 47.6 |
| Kotlin | 95.2 / 95.0 | 64.2 / 62.7 | 53.1 / 47.2 | 45.8 / 33.5 | 30.6 / 6.9 |
| Ruby | 96.2 / 94.6 | 33.2 / 24.9 | 57.3 / 47.1 | 34.1 / 7.3 | 34.0 / 8.8 |
| C# | 90.9 / 96.0 | 62.9 / 34.7 | 54.5 / 26.7 | 33.0 / 0 | 51.6 / 1.0 |
| JavaScript | 93.7 / 64.1 | 81.3 / 10.3 | 69.1 / 21.8 | 69.1 / 20.5 | 57.1 / 0 |
| C | 94.3 / 86.7 | 80.4 / 91.1 | 77.6 / 11.1 | 71.5 / 71.1 | 77.1 / 2.2 |
| Python | 95.1 / 99.8 | 92.3 / 95.0 | 70.0 / 4.9 | 51.0 / 68.1 | 66.0 / 14.9 |
| Rust | 94.7 / 91.8 | 75.7 / 35.9 | 66.6 / 46.2 | 39.4 / 9.1 | 36.6 / 0 |

**Python and Rust.** Both rows are from the maps of this same run. Rust was judged by rust-analyzer, on 7
repositories. Python was scored on 27 December 2026 by Jedi, on 12 repositories and on 6,000 call sites
picked at random of 97,531. Jedi named 2,207 uses inside and 536 between, against 2,770 and 129 in the first table,
so the two Python rows cannot be compared. We have not looked into why the counts differ. Jedi's answers move by
about half a point from one run to the next. GitNexus counts the lines of Python from 0, so
its places were read one line further on.

**Why some numbers differ from the tables above.** A repository that the list does not pin to a commit was
downloaded again for this run, so its code is newer. Most languages came out the same. C# did not: the judge named
5,640 uses inside its repositories here, against 5,522 before, and CodeMozo found 90.9% inside and 96.0% between,
against 96.5% and 100%. We have not yet looked into which of the new code it misses.

## Where the others are ahead

- **More languages.** Graphify reads about 40 and CBM lists about 165. CodeMozo reads 31.
- **More than code.** They also read documents or infrastructure files.
- **Windows.** Both are in use on Windows. CodeMozo has a download for Windows since 0.1.2 and passes its tests
  there, but a whole session of an AI assistant has not been tried there.

## The repositories

Each link opens the version that was read, where it was recorded.

- **Python**: anyio, click, FastAPI, h11, httpcore, httpx, idna, Jedi, parso, Pydantic, Starlette, Uvicorn
- **TypeScript**: [nestjs/nest](https://github.com/nestjs/nest/tree/f91d8be8b4ea), [nestjs/config](https://github.com/nestjs/config/tree/34edaf915ae6), [nestjs/typeorm](https://github.com/nestjs/typeorm/tree/7a34540a3013), [nestjs/swagger](https://github.com/nestjs/swagger/tree/878c0d6889fe), [nestjs/jwt](https://github.com/nestjs/jwt/tree/4c0e8345e698), [nestjs/passport](https://github.com/nestjs/passport/tree/06ffbcf4e855), [nestjs/mongoose](https://github.com/nestjs/mongoose/tree/0e4d659a21b1), [nestjs/terminus](https://github.com/nestjs/terminus/tree/768cbb93da95), [nestjs/schedule](https://github.com/nestjs/schedule/tree/8f5d7c716939), [nestjs/throttler](https://github.com/nestjs/throttler/tree/df6ae5a3c4cf), [nestjs/cqrs](https://github.com/nestjs/cqrs/tree/17049354d1d9), [nestjs/bull](https://github.com/nestjs/bull/tree/db24158be79b), [nestjs/axios](https://github.com/nestjs/axios/tree/b703a9733d3a), [nestjs/event-emitter](https://github.com/nestjs/event-emitter/tree/49a072a9d1ec), [nestjs/serve-static](https://github.com/nestjs/serve-static/tree/ca889d6cc494), [nestjs/cache-manager](https://github.com/nestjs/cache-manager/tree/66b895107238), [nestjs/graphql](https://github.com/nestjs/graphql/tree/c26cc05030d1), [lujakob/nestjs-realworld-example-app](https://github.com/lujakob/nestjs-realworld-example-app/tree/c1c2cc4e448b), [gothinkster/angular-realworld-example-app](https://github.com/gothinkster/angular-realworld-example-app/tree/a7a19c511b0b)
- **JavaScript**: [expressjs/express](https://github.com/expressjs/express/tree/43fca52d28a4), [expressjs/body-parser](https://github.com/expressjs/body-parser/tree/ce0ae132c13f), [expressjs/session](https://github.com/expressjs/session/tree/30e5f8ad74e1), [expressjs/cors](https://github.com/expressjs/cors/tree/5317ebe670db), [expressjs/morgan](https://github.com/expressjs/morgan/tree/b1272e70812d), [expressjs/serve-static](https://github.com/expressjs/serve-static/tree/47f66397b69d), [pillarjs/router](https://github.com/pillarjs/router/tree/d4f4d863778a), [pillarjs/send](https://github.com/pillarjs/send/tree/4d246b3429f3), [pillarjs/finalhandler](https://github.com/pillarjs/finalhandler/tree/17a43509f8c3), [jshttp/http-errors](https://github.com/jshttp/http-errors/tree/814207e1f69e), [jshttp/on-finished](https://github.com/jshttp/on-finished/tree/00ed69c7cf01), [jshttp/type-is](https://github.com/jshttp/type-is/tree/74fc347aab35), [jshttp/accepts](https://github.com/jshttp/accepts/tree/19db02a05c32), [jshttp/content-type](https://github.com/jshttp/content-type/tree/e95453c4637f), [jshttp/cookie](https://github.com/jshttp/cookie/tree/a437ef03993a), [jshttp/mime-types](https://github.com/jshttp/mime-types/tree/3a1187ee2138), [jshttp/negotiator](https://github.com/jshttp/negotiator/tree/14b0a7b88e7e), [jshttp/etag](https://github.com/jshttp/etag/tree/ea49ad3e60e0), [jshttp/fresh](https://github.com/jshttp/fresh/tree/388c73ea2bfd), [jshttp/statuses](https://github.com/jshttp/statuses/tree/46db24af6605)
- **C#**: [ardalis/Specification](https://github.com/ardalis/Specification), [ardalis/GuardClauses](https://github.com/ardalis/GuardClauses), [ardalis/Result](https://github.com/ardalis/Result), [ardalis/SmartEnum](https://github.com/ardalis/SmartEnum), [ardalis/CleanArchitecture](https://github.com/ardalis/CleanArchitecture), [dotnet-architecture/eShopOnWeb](https://github.com/dotnet-architecture/eShopOnWeb), [jbogard/MediatR](https://github.com/jbogard/MediatR)
- **Java**: [apache/commons-lang](https://github.com/apache/commons-lang), [apache/commons-text](https://github.com/apache/commons-text), [apache/commons-io](https://github.com/apache/commons-io), [apache/commons-csv](https://github.com/apache/commons-csv), [google/gson](https://github.com/google/gson), [jhy/jsoup](https://github.com/jhy/jsoup), [spring-projects/spring-petclinic](https://github.com/spring-projects/spring-petclinic)
- **Kotlin**: [square/okio](https://github.com/square/okio), [square/okhttp](https://github.com/square/okhttp), [square/moshi](https://github.com/square/moshi), [square/kotlinpoet](https://github.com/square/kotlinpoet), [square/retrofit](https://github.com/square/retrofit), [cashapp/turbine](https://github.com/cashapp/turbine), [JakeWharton/timber](https://github.com/JakeWharton/timber)
- **PHP**: [guzzle/guzzle](https://github.com/guzzle/guzzle), [guzzle/psr7](https://github.com/guzzle/psr7), [guzzle/promises](https://github.com/guzzle/promises), [php-fig/http-message](https://github.com/php-fig/http-message), [php-fig/http-factory](https://github.com/php-fig/http-factory), [php-fig/http-client](https://github.com/php-fig/http-client), [php-fig/log](https://github.com/php-fig/log), [php-fig/container](https://github.com/php-fig/container), [Seldaek/monolog](https://github.com/Seldaek/monolog), [slimphp/Slim](https://github.com/slimphp/Slim), [nikic/FastRoute](https://github.com/nikic/FastRoute), [symfony/event-dispatcher](https://github.com/symfony/event-dispatcher), [symfony/event-dispatcher-contracts](https://github.com/symfony/event-dispatcher-contracts), [symfony/console](https://github.com/symfony/console), [symfony/string](https://github.com/symfony/string), [symfony/service-contracts](https://github.com/symfony/service-contracts)
- **Apex**: [apex-enterprise-patterns/fflib-apex-mocks](https://github.com/apex-enterprise-patterns/fflib-apex-mocks), [apex-enterprise-patterns/fflib-apex-common](https://github.com/apex-enterprise-patterns/fflib-apex-common), [apex-enterprise-patterns/force-di](https://github.com/apex-enterprise-patterns/force-di), [apex-enterprise-patterns/at4dx](https://github.com/apex-enterprise-patterns/at4dx), [jongpie/NebulaLogger](https://github.com/jongpie/NebulaLogger), [trailheadapps/apex-recipes](https://github.com/trailheadapps/apex-recipes), [mitchspano/trigger-actions-framework](https://github.com/mitchspano/trigger-actions-framework), [apex-enterprise-patterns/fflib-apex-common-samplecode](https://github.com/apex-enterprise-patterns/fflib-apex-common-samplecode)
- **Go**: [spf13/cobra](https://github.com/spf13/cobra), [spf13/pflag](https://github.com/spf13/pflag), [spf13/viper](https://github.com/spf13/viper), [spf13/afero](https://github.com/spf13/afero), [spf13/cast](https://github.com/spf13/cast), [prometheus/client_golang](https://github.com/prometheus/client_golang), [prometheus/common](https://github.com/prometheus/common), [prometheus/procfs](https://github.com/prometheus/procfs), [prometheus/client_model](https://github.com/prometheus/client_model), [hashicorp/go-plugin](https://github.com/hashicorp/go-plugin), [hashicorp/go-hclog](https://github.com/hashicorp/go-hclog), [hashicorp/yamux](https://github.com/hashicorp/yamux), [hashicorp/go-multierror](https://github.com/hashicorp/go-multierror), [hashicorp/errwrap](https://github.com/hashicorp/errwrap), [gin-gonic/gin](https://github.com/gin-gonic/gin), [gin-contrib/sse](https://github.com/gin-contrib/sse)
- **Rust**: [BurntSushi/memchr](https://github.com/BurntSushi/memchr), [BurntSushi/aho-corasick](https://github.com/BurntSushi/aho-corasick), [rust-lang/regex](https://github.com/rust-lang/regex), [BurntSushi/bstr](https://github.com/BurntSushi/bstr), [BurntSushi/walkdir](https://github.com/BurntSushi/walkdir), [BurntSushi/same-file](https://github.com/BurntSushi/same-file), [BurntSushi/ripgrep](https://github.com/BurntSushi/ripgrep)
- **Ruby**: [dry-rb/dry-core](https://github.com/dry-rb/dry-core), [dry-rb/dry-logic](https://github.com/dry-rb/dry-logic), [dry-rb/dry-types](https://github.com/dry-rb/dry-types), [dry-rb/dry-struct](https://github.com/dry-rb/dry-struct), [dry-rb/dry-schema](https://github.com/dry-rb/dry-schema), [dry-rb/dry-validation](https://github.com/dry-rb/dry-validation), [dry-rb/dry-initializer](https://github.com/dry-rb/dry-initializer), [dry-rb/dry-inflector](https://github.com/dry-rb/dry-inflector), [dry-rb/dry-configurable](https://github.com/dry-rb/dry-configurable), [dry-rb/dry-monads](https://github.com/dry-rb/dry-monads), [rack/rack](https://github.com/rack/rack), [sinatra/sinatra](https://github.com/sinatra/sinatra), [sinatra/mustermann](https://github.com/sinatra/mustermann), [jeremyevans/tilt](https://github.com/jeremyevans/tilt), [lostisland/faraday](https://github.com/lostisland/faraday), [lostisland/faraday-net_http](https://github.com/lostisland/faraday-net_http)
- **C**: [madler/zlib](https://github.com/madler/zlib), [pnggroup/libpng](https://github.com/pnggroup/libpng), [madler/pigz](https://github.com/madler/pigz), [madler/sunzip](https://github.com/madler/sunzip), [DaveGamble/cJSON](https://github.com/DaveGamble/cJSON), [benhoyt/inih](https://github.com/benhoyt/inih), [lz4/lz4](https://github.com/lz4/lz4), [antirez/linenoise](https://github.com/antirez/linenoise), [antirez/sds](https://github.com/antirez/sds)
- **C++**: [google/leveldb](https://github.com/google/leveldb), [google/crc32c](https://github.com/google/crc32c), [google/snappy](https://github.com/google/snappy), [jbeder/yaml-cpp](https://github.com/jbeder/yaml-cpp), [leethomason/tinyxml2](https://github.com/leethomason/tinyxml2), [fmtlib/fmt](https://github.com/fmtlib/fmt), [gabime/spdlog](https://github.com/gabime/spdlog)
- **PowerBuilder**: [OpenSourcePFCLibraries/2025-Workspace](https://github.com/OpenSourcePFCLibraries/2025-Workspace), [OpenSourcePFCLibraries/2019](https://github.com/OpenSourcePFCLibraries/2019), [Appeon/PowerBuilder-RibbonBar-Example](https://github.com/Appeon/PowerBuilder-RibbonBar-Example), [Appeon/PowerBuilder-RestClient-Example](https://github.com/Appeon/PowerBuilder-RestClient-Example), [informaticon/pb-exception-framework](https://github.com/informaticon/pb-exception-framework), [xlat/pbjson](https://github.com/xlat/pbjson), [thansuoi113/PowerBuilder-Framework-Advanced-GUI](https://github.com/thansuoi113/PowerBuilder-Framework-Advanced-GUI), [braveprince86/ERP](https://github.com/braveprince86/ERP)
- **Swift**: [Alamofire/Alamofire](https://github.com/Alamofire/Alamofire), [onevcat/Kingfisher](https://github.com/onevcat/Kingfisher)
- **Scala**: [com-lihaoyi/fastparse](https://github.com/com-lihaoyi/fastparse), [scopt/scopt](https://github.com/scopt/scopt)
- **Lua**: [nvim-telescope/telescope.nvim](https://github.com/nvim-telescope/telescope.nvim), [rxi/lume](https://github.com/rxi/lume)
- **Elixir**: [elixir-plug/plug](https://github.com/elixir-plug/plug), [michalmuskala/jason](https://github.com/michalmuskala/jason)
- **Haskell**: [koalaman/shellcheck](https://github.com/koalaman/shellcheck), [haskell/mtl](https://github.com/haskell/mtl)
- **OCaml**: [ocsigen/lwt](https://github.com/ocsigen/lwt), [c-cube/qcheck](https://github.com/c-cube/qcheck)
- **Bash**: [nvm-sh/nvm](https://github.com/nvm-sh/nvm), [bats-core/bats-core](https://github.com/bats-core/bats-core)
- **R**: [tidyverse/dplyr](https://github.com/tidyverse/dplyr), [r-lib/cli](https://github.com/r-lib/cli)
- **PowerShell**: [dahlbyk/posh-git](https://github.com/dahlbyk/posh-git), [pester/Pester](https://github.com/pester/Pester)
- **Dart**: [dart-lang/args](https://github.com/dart-lang/args), [dart-lang/shelf](https://github.com/dart-lang/shelf)
- **Zig**: [Hejsil/zig-clap](https://github.com/Hejsil/zig-clap), [zigtools/zls](https://github.com/zigtools/zls)
- **Erlang**: [ninenines/cowboy](https://github.com/ninenines/cowboy), [ninenines/ranch](https://github.com/ninenines/ranch)
- **Elm**: [elm/core](https://github.com/elm/core), [rtfeldman/elm-spa-example](https://github.com/rtfeldman/elm-spa-example)
- **Groovy**: [spockframework/spock](https://github.com/spockframework/spock), [jenkinsci/job-dsl-plugin](https://github.com/jenkinsci/job-dsl-plugin)
- **Julia**: [JuliaData/DataFrames.jl](https://github.com/JuliaData/DataFrames.jl), [FluxML/Flux.jl](https://github.com/FluxML/Flux.jl)
- **Objective-C**: [AFNetworking/AFNetworking](https://github.com/AFNetworking/AFNetworking), [SDWebImage/SDWebImage](https://github.com/SDWebImage/SDWebImage)
- **F#**: [fsprojects/Argu](https://github.com/fsprojects/Argu), [giraffe-fsharp/Giraffe](https://github.com/giraffe-fsharp/Giraffe)
- **Databases**: ckan/ckan, ckan/ckanext-harvest, ckan/ckanext-spatial, ckan/ckanext-xloader, ckan/ckanext-pages,
  ckan/ckanext-showcase, ckan/ckanext-dcat, ckan/ckanext-archiver, ckan/ckanext-qa, ckan/ckanext-issues,
  fastapi/full-stack-fastapi-template, devrimgunduz/pagila, jOOQ/sakila, typeorm/typeorm and django/djangoproject.com,
  as they were on 18 December 2026, with eShopOnWeb, Spring PetClinic and the NestJS RealWorld example as listed above.

The scripts that ran the judges and the scorers are in [`accuracy/`](../accuracy/README.md), with the list of repositories. The hand checks of the 17 languages without such a judge are not.
