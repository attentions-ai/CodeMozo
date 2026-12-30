# Design

## Parts

| Part | Job |
|---|---|
| Reader | Turns each source file into plain facts: definitions, imports, calls, text. The only part that knows a language's syntax. Uses tree-sitter. |
| Spec | Says, for each language, which files are its own and which of the linker's rules hold for it. Each language keeps its reader and its Spec in its own folder, `src/lang/<language>/`. |
| Format | Reads a file that is not code, as `.env` or Docker Compose, into the settings, services and commands it holds. Each format keeps its reader and its Spec in its own folder, `src/format/<format>/`. |
| Linker | Turns facts into links: inside a repository, across repositories, then web calls, tables, settings and the commands that start a file. |
| Questions | Lists addresses that are not in the code, with likely answers, and keeps what the user says. |
| Store | Keeps the map in one SQLite file. |
| Kept facts | Keeps the facts of each file next to the map, in `codemozo.db.facts`, so that a file that did not change is not read again. |
| Freshness | Says whether the code changed since the map was made, without reading the code again. |
| Answer | Walks links backwards and prints text or JSON. |
| Change | Reads a patch and answers for everything that the change removes or touches. |
| Status | Says how far to trust the map: its age, what was read, how sure the links are, what stayed open. |
| Scorer | Compares the map with a list of right answers. Runs with the tests. |
| View | One offline web page, from all repositories down to the line that proves a link. |

## What a link is

A link goes from the symbol that uses something to the symbol it uses. It has a kind, a sureness and
a proof. The proof is a list of steps, each with a file, a line and a reason, because one link can
depend on several places: an import, a name passed on by `__init__.py`, and the definition.

| Sureness | Meaning |
|---|---|
| `certain` | Every step is written in the code. |
| `likely` | One step depends on something the code states but does not guarantee, such as a type hint. |

Anything weaker is not a link. It is stored as an unresolved use with the reason, and answers show
it separately. A matching name is never enough.

The map stores no source code and no setting values. It does store
the method and path of a web call that stayed unclear, and the name of the setting it uses.

## Rules for finding links

- **Imports.** A dotted name means a file under the nearest source folder above the importing file.
  Many repositories use the same top-level name, such as `app`, and one repository can hold several.
  Only when the repository has no such module can the name mean a shared package in another one.
  A file inside a package can have the name of a package from elsewhere, such as `redis.py`. Then
  `import redis` means the one from elsewhere, if the repository asks for it.
- **A name set again.** After `lamp = lamp()` at the top of a file, `lamp` means the result, no longer
  the function. Inside an `if` or a `try` that may not happen, so the name keeps both meanings and the
  link is `likely`.
- **Shared packages.** The name must belong to exactly one other repository.
- **Versions of packages.** A manifest names its own package and its version: `pyproject.toml`
  (`[project]` and Poetry's `[tool.poetry]`) and `package.json`. A file asks for a package with the
  version it wants: a line of `requirements.txt`, a dependency of `pyproject.toml` or of
  `package.json`. A lock file holds the version that a tool picked: `package-lock.json`,
  `poetry.lock` and `uv.lock`. Each of these is a symbol of the kind `package`, named by the package
  and the version as the file writes it, as `harbor-kit 1.4.0` and `harbor-kit ==1.2.0`. A link of
  the kind `package` goes from the line that asks to the manifest that names the package, so
  `codemozo breaks "harbor-kit 1.4.0"` lists every file that asks for the package, each with its
  version. A name is the same package only among the files of one tool, and Python compares names
  without case and with `-`, `_` and `.` as one. A manifest that asks for a package of its own name is a
  sample named after that package, and is not it. A `package.json` with `"private": true` is never published, as a sample named after the
  package it shows, so it is meant only by a file of its own repository that takes it from there,
  with `workspace:`, `file:`, `link:` or `portal:`. When two manifests name the package, the line is
  reported as unresolved. A package that no manifest of the code names is not kept. The link is
  certain when the version of the manifest is one that the line asks for, as `1.4.0` for `^1.2` or
  `>=1.2,<2`, or when the line takes the package from its own repository. Otherwise only the name
  says that it is this package, as when the code at hand is newer than the version that is asked
  for, and the link is likely. Not read
  yet: `go.mod`, `Cargo.toml`, Maven, Gradle, `Gemfile`, `yarn.lock`, `pnpm-lock.yaml`, and a
  package that a lock file takes from a folder.
- **Calls and methods.** The type of the object comes from type hints, constructors, return types and
  parent classes.
- **No type hint.** A parameter is what its callers pass. Reading starts again until nothing new is
  learned. What a test passes to real code does not count, because it is often a fake. What a round
  learns of a parameter is added to what the rounds before learned, so that the rounds come to
  an end. A round after the first reads only the files whose links depend on a parameter that got
  something new. Every other file keeps what it gave in the round that last read it, and all of it
  is put together in the order of the files, so the map is the one that reading everything in
  every round gives.
- **A name in the body of a class (Python).** A name that the body sets on a line above is the
  class's own, as `berth` in `free = berth` under `berth = 3`. In `berth = berth` the second one
  is the file's. A name that only a method sets, as `self.berth = 3`, is not seen in the body.
- **Values.** A function passed as a value, used as a decorator or named in a type hint is a use too.
- **Names in text.** Some code names what it uses in text. `importlib.import_module("latch.locks")`
  takes in the module, and what is used of it afterwards is followed. `getattr(locks, "turn")` uses
  `turn`. Ruby's `bolt.send(:slide, 2)`, `public_send` and `__send__` call `slide` of the bolt, as
  `bolt.slide(2)` does. Java's `Class.forName("harbor.latch.Hasp")` uses the class, and
  `Hasp.class.getMethod("close")`, `getDeclaredMethod`, `getField` and `getDeclaredField` use the
  member. A dynamic `import("./knots")` of JavaScript is an import. The name counts when the code
  writes it as text in the call, or as a constant that is set once, to text. Then the link is as
  certain as the same use written plainly. A variable of a function is no constant, because the code
  can give it another value on the way. With any other name nothing is linked, and the use is
  reported as unresolved: `the name of the module is made when the code runs`, `the name of the
  class is made when the code runs`, or `the name is made when the code runs` for a member of a
  module or a class that is known. Not followed yet: `getMethod` on a variable whose written type is
  `Class<?>`, Ruby's `constantize`, PHP's `call_user_func`, and Go's and C#'s reflection.
- **Web calls.** The HTTP method and the full path must match one route, following routers and their
  prefixes. That is not enough, because another company can use the same path. Something must also
  show whose address it is: the path starts with the service's name, the setting or client is named
  after it, a gateway's list says so, or the user said so. The routes of FastAPI and Flask are read. A
  prefix from a setting that no file sets is the value that the code gives it.
- **Routes of Flask.** An app is `Flask(...)` and a router is `Blueprint(..., url_prefix="/slips")`. A
  route is `@bp.route("/<int:slip_id>", methods=["GET"])`, `@bp.get(...)` and the like, or
  `add_url_rule("/slips", view_func=list_slips)`. Without `methods` a route takes `GET`. A class of
  views, as `view_func=SlipView.as_view("slip")`, gives one route for each of its functions `get`,
  `post`, `put`, `patch` and `delete`. `<name>` is one part of the path, `<int:name>` one part of
  digits only, and `<path:name>` all that is left of it. A part with fixed text, as `chart.<ext>`,
  takes only a word with that text. Flask puts one slash between a prefix and a
  path that starts without one. `app.register_blueprint(bp, url_prefix="/crews")` adds the blueprint, in the same file or
  in another one, and the prefix given there comes in the place of the blueprint's own, as Flask does
  it. A blueprint that no app adds serves nothing. `app.test_client()` in a test sends its calls to the
  app. An app of Flask is never read as a gateway that sends calls on. A route or a blueprint under another host name, as `subdomain="pilots"`, gets no call, and a test
  that names another host, as `client.get("/", base_url=...)`, gives none. Two more kinds of route get no call. A route with no fixed part that takes any path, as
  `/<path:rest>`, because a route that was not read may take the call first. And a route that a test
  sets on an app it was given, for a call in another function: tests often share one app from a
  fixture, each test gets a new one, and each sets its own routes on it. Not read: blueprints that code adds in a loop or by name, flask-restful and flask-restx, and
  Flask-AppBuilder's `@expose`.
- **Web pages.** JavaScript and TypeScript call with `fetch`, axios, a client that `axios.create`
  makes with its `baseURL`, and Angular's `HttpClient`. A path alone, as `fetch("/api/ships/1")`,
  goes to the address that the page was loaded from, which the code does not say. So does a client
  made with a path alone, as `axios.create({ baseURL: "/api" })`. It becomes the
  question `page_address`, and its calls stay unresolved until it is answered.
- **Clients that orval writes.** A client that orval writes when the code is built is often not kept
  in the repository. `orval.config.ts` says which contract it is made from and where its code goes, so
  an import from there uses that client. orval names each function after an operation of the
  contract, as `readShip`, `useReadShip` or `getReadShipQueryOptions`, so a call goes to the route that
  serves that operation, or else to the operation. A name that fits no operation stays unresolved,
  and so does every call when the settings rename the functions or change the contract first. With
  orval's `axios` client, a function as `getShips()` makes the functions, and their calls are linked.
- **Clients that hey-api and openapi-generator write.** The same holds for them. Their settings are
  `openapi-ts.config.ts`, `openapitools.json`, or the script of `package.json` that runs the tool, as
  `openapi-generator-cli generate -i ../api/openapi.yaml -g typescript-axios -o src/api`. hey-api names
  each function after an operation, as `readShip`, `readShipOptions` and `readShipMutation`.
  openapi-generator writes a class for each tag of the contract, as `ShipsApi`, with a function for each
  operation. Only its TypeScript clients are read. A copy of its client that is kept in the repository
  is linked too: each function of a class is linked to the route of its operation.
- **An object of clients.** Code often keeps the clients in one object, as
  `const api = { ships: new ShipsApi(config) }`. A call as `api.ships.readShip(1)` is followed through
  the key of the object.
- **A contract in several files.** A path of an OpenAPI contract can be written in another place and
  named with `$ref`, as `$ref: './paths/ships.yaml#/ship'`. The operations of that place are read, in
  the same file or in another file of the repository, and they are at the line that names the place.
  The fields of what an operation answers are no symbols yet, in one file or in several.
- **gRPC.** A `.proto` file is a contract: its services, rpcs, messages and fields are symbols. protoc
  writes code from it that is kept in the repository, and that code says which contract it comes from,
  as `// source: harbor/ship.proto`. Its names are fixed by the tool: `ShipServiceClient` and
  `ShipServiceServer` in Go, `ShipServiceStub` and `ShipServiceServicer` in Python. The linker links the
  code to those names as to any code, and `rpc.rs` carries each link on to the contract. A function
  that answers an rpc is linked to the rpc with the kind `contract`. A call of an rpc is a `web` link to
  the function that answers it, in any repository, when exactly one outside the tests does, and else to
  the rpc. Such a link is only likely, as a service in a language that is not linked yet may answer the
  rpc too. In Go, a
  read of a field of a message is a `field` link to the field of the contract. The contract must fit
  the written code in full: every rpc and field has its name there, and the code has no rpc or field
  more. When a repository keeps its own copy of a contract, all copies that say the same count as one,
  and the links go to the copy highest in its repository. Java and JavaScript are not linked yet:
  their written code is not kept in the repository, or is made while the program runs.
- **Jobs, queues and topics.** Code that puts a job in a queue or sends a message is linked to the
  code that handles it, with the kind `queue`. Three ways of naming the handler are read.
  By the function or the class: `haul.delay(...)`, `haul.apply_async(...)` and `haul.s(...)` of a
  function marked as a task of Celery (`@shared_task`, `@app.task`), `sound.send(...)` of an actor of
  dramatiq, `weigh.delay(...)` of a function marked `@job` of RQ, and in Ruby
  `RigWorker.perform_async(...)`, `perform_in`, `perform_at` and `PaintJob.perform_later(...)`, also
  after `.set(...)` and as `self.class.perform_async(...)`, of a class that includes
  `Sidekiq::Worker`, `Sidekiq::Job` or `Sidekiq::IterableJob` or is built on `ActiveJob::Base` or
  `ApplicationJob`: the link goes to its `perform`, or to `each_iteration` when it has none.
  By the name of a task: Celery's `app.send_task("tow.release")` names the task whose mark gives that
  name, or else the function at that path, as `tow.tasks.haul`. By the name of a topic or a queue:
  Spring's `kafkaTemplate.send("gong.rung", ...)` reaches each function marked
  `@KafkaListener(topics = "gong.rung")`, and `rabbitTemplate.convertAndSend("gong.polish", ...)` each
  one marked `@RabbitListener(queues = "gong.polish")`. With the exchange `""` RabbitMQ takes the key
  as the name of the queue, so `convertAndSend("", "gong.polish", ...)` is read the same way.
  A name counts when the code says it, as text or as a constant. The rest is reported as unresolved,
  with the reason: a name that is made when the code runs, one that a setting gives, as
  `"${gong.topic}"`, a message sent through a named exchange of RabbitMQ, a send that names no topic
  because the message or the template holds it, a listener whose mark gives no name, and a job whose
  class is chosen when the code runs, as `kind.perform_async(...)`. Between repositories a name is
  not enough, because each can have a broker of its own: a handler in the same repository is
  certain, one in another repository is only likely, and its proof says so. A task has one handler,
  the one of the same repository or else the only one of the others, and with two the use stays
  unresolved. A topic can have many listeners, and each is linked. Code outside the tests is never
  linked to a handler of the tests. A function that is no task, and a class that is no job or has a
  method of that name of its own, get no such link. Not read yet: a task that a wrapper of the
  project's own marks, one found with `getattr` or kept in an attribute, the job classes of a gem,
  the clients of Kafka and RabbitMQ outside Spring, Kafka Streams, SQS and SNS, Redis, BullMQ, NATS,
  Spring Cloud Stream, and what a queue is bound to in RabbitMQ.
- **GraphQL.** A `.graphql`, `.graphqls` or `.gql` file is a schema, a document, or both. The types and
  fields of a schema are symbols, and so is each query, mutation, subscription and fragment of a
  document. A function answers a field when the framework's own mark says so: `@QueryMapping`,
  `@MutationMapping`, `@SubscriptionMapping` and `@SchemaMapping` of Spring, `@DgsQuery`, `@DgsMutation`,
  `@DgsSubscription` and `@DgsData` of DGS, and `@Query()`, `@Mutation()`, `@Subscription()` and
  `@ResolveField()` of NestJS. It is linked to the field with the kind `contract`. A document's pick
  of a field of `Query`, `Mutation` or `Subscription` is a `web` link to the function that answers the
  field, when exactly one does, and else to the field. Each field it picks inside is a `field` link to
  the field of the schema. A document that picks a field the schema does not have gets no link at
  all: it was written for another schema. The schema is one of the same project, the folder with the
  build file, as `package.json` or `pom.xml`: the nearest by folder. A document of a project with no
  schema uses one of another project of the repository, or else the only schema read that has its
  fields, and those links are only likely.
  Resolvers of gqlgen and of Apollo's objects, and documents in `gql` strings of the code, are not
  linked yet.
- **Commands that start a file.** A Dockerfile's `RUN`, `ENTRYPOINT` and `CMD` and a Compose
  service's `command` and `entrypoint` start programs. They are read as text; nothing is run. When
  the program is a file of the code, as `./tools/start.sh`, or runs one, as `python app/worker.py`,
  the command is linked to the file with the kind `runs`. The file is found by its place in the
  image, through `WORKDIR`, `COPY` and the folder that the image is built from. A Dockerfile that
  no Compose service builds is taken to be built from its own folder, which is only likely. A
  command after an entry script of the code, as `ENTRYPOINT ["./start.sh"]`, is likely too. A tool
  from outside, as `uvicorn`, gives no link. The scripts and the `bin` of `package.json` are
  commands too. They run in the folder of the file, so a path there is a path of the code, and a
  script that runs another, as `npm run build`, starts what that one starts. A module of
  Python is a file too: `python -m app.main`, and `uvicorn app.main:app` or `gunicorn` with the
  module before the colon, from the folder that the command runs in or that `--chdir` or
  `--app-dir` gives. A module that is not in the code there comes with Python or is installed,
  and nothing is said of it. Each line of a task of a Makefile is a command that runs in the
  folder of the Makefile, with the plain values that the file gives its names, as `$(PYTHON)`.
  Each step with `run:` of a workflow in `.github/workflows` is a command that runs at the top
  of the repository, or in the folder that `working-directory` gives. A file that a build writes, as `dist/main.js`, is not in the code. When a
  `tsconfig.json` says that the folder `dist` is made from the folder `src` (`outDir` and
  `rootDir`), the command is linked to the source, `src/main.ts`, as likely, with that line as
  proof. Not read yet: the steps of other CI systems, and what other build tools write.
  A change of a function that the top of a started file calls reaches the command as INDIRECT.
- **Fields of an answer.** A route answers with its `response_model`, or else with what its function
  gives back, as the model that a service makes. The page reads the answer as the type that its
  function gives back, as `Promise<Ship>` or `res.data as Ship`, or that the call names, as
  `http.get<Ship>(url)`. The fields of the two types are paired by name, as `shipId` and `ship_id`, and
  so are the types they hold. Each pair is a `field` link from the page's field to the answer's, so a
  field that a route stops sending reaches the code that reads it. A call that only may go to the
  route gives pairs that are only maybe, kept apart as unresolved. A route of Flask answers with
  the object that `jsonify` gets. An answer that is a dict has no fields that CodeMozo knows.
- **Answers that a page keeps.** A page often keeps the answer in a state and reads it later:
  `const [ship, setShip] = useState(null)`, then `setShip(res.data)` or `setShip(await res.json())`
  in an effect, then `ship.name` in what it draws. The linker follows the answer of a web call of
  JavaScript or TypeScript through the code: `res.data`, `res.json()`, `await`, `then`, a function of
  the page's own code that gives the answer back, and the state that it is set in. Each read of a
  field is a `field` link from the code that reads it to the field of what the route answers, so a
  field that the route stops sending reaches the page. The way into the answer must fit its shape:
  `ships.map((s) => s.name)` and `ships[0].name` read a field of one thing of a list, and
  `ship.rail.maker` a field of the class that `rail` holds. `ships.length` of a list is no field. A
  read of the answer itself, with no state between, is linked the same way. When the state names its
  type, as `useState<Ship | null>(null)`, the fields of that type are paired with those of the answer
  too. The `data` of react-query's `useQuery` is what its `queryFn` gives back. These links are only
  likely, as the web call is.
  A state gets no link when nothing says what it holds: it is set from several web calls, or also with
  a value that is no answer, or its setter is used as a value, as in `<Editor onSave={setShip} />`,
  so other code can set anything. `null`, `[]` and the like only empty a state. Such a read is
  reported as unresolved, with the fields that it may be. An answer that other code changes first,
  as `setShip(tidy(res.data))`, is not followed at all. Not followed yet: an answer that a component
  gets from another one, a store or a reducer, `useSWR`, and Vue, whose `.vue` files are not read.
- **Helpers.** A web call belongs to the line that gives the path and the address, however many
  helpers it passes through.
- **Gateways.** A route that forwards anything to another service is never the final target. The call
  is followed through the gateway's YAML list to the real service.
- **Tests and web calls.** A test that runs the app itself is linked to the route. Any other address
  in a test is made up, so it is left out.
- **Tests.** The same links, marked as coming from a test.

## Databases

A table is a symbol, as a class is. SQL that names a table uses it, so changing the table breaks
that SQL, in every repository.

- **Where a table is defined.** `CREATE TABLE` and `CREATE VIEW` in a `.sql` file or a string of the
  code, a create in a migration, such as Alembic's `op.create_table("berths")` or Entity Framework's
  `migrationBuilder.CreateTable(name: "Berths")`, SQLAlchemy's `Table("berths", metadata)`, and a
  model class. A model class is the table: SQL that names the table uses the class.
  - Python: `__tablename__ = "berths"`, SQLModel's `table=True`, and a Django model, named by its
    `Meta.db_table` or else `app_model`, after the folder of its app. An abstract or proxy model
    makes no table.
  - C#, Entity Framework: `[Table("berths", Schema = "harbor")]`, a `DbSet<Berth> Berths` of a context,
    and `ToTable("berths")` in an `IEntityTypeConfiguration<Berth>`, which comes first.
    A context names it too, in `OnModelCreating`: `modelBuilder.Entity<Berth>().ToTable("berths")`,
    `modelBuilder.Entity<Berth>(b => { b.ToTable("berths", "harbor"); })`, and the form of the
    snapshots that the tools write, `modelBuilder.Entity("Harbor.Quay.Berth", b => { ... })`, where
    the text must name one class of the code with its namespace.
  - Java and Kotlin, JPA: `@Entity` with `@Table(name = "berths")`, or else named after the class, as
    `berth_slot` for `BerthSlot`. Its entity name names it too, because JPQL uses that.
  - TypeScript, TypeORM: `@Entity("berths")`, `@Entity({ name: "berths" })` or `@ViewEntity`, or else
    named after the class.
- **Where it is used.** SQL in a `.sql` file, and SQL in any string of the code, read with a grammar
  of SQL, also when the code puts the string together. Values put into the text, such as `%s`,
  `:name` or `{table}`, are left out. A string that only looks like SQL, such as "Select a berth from
  the list", names no table that is defined, so it links nothing. The calls of an Entity Framework
  migration that change a table, such as `DropTable` or `AddColumn(table: "berths")`, use it too.
- **DataWindows.** A DataWindow of PowerBuilder (`.srd`, as a file or inside a `.pbl` library)
  holds the SQL that fills it, in `retrieve="..."`. SQL as text is read as any other SQL, without the
  values that the code gives, as `:ad_depth`. Of PowerBuilder's own form, `PBSELECT(...)`, the
  tables and the columns that are shown are read, not its `WHERE`, its joins or its computed
  columns. `update="berths"` names the table that changed rows are written to. A DataWindow that a
  stored procedure fills (`procedure="..."`), and the code that puts a DataWindow in a window, are
  not read.
- **Stored procedures.** A `.sql` file defines a procedure or a function, and the tables that its
  body names are used by it. `CALL open_gate(3)`, and SQL Server's `EXEC open_gate 3` and `EXECUTE
  open_gate`, call it, in a `.sql` file, inside another procedure, and in a string of the code that
  is the call and nothing else. Python's `cursor.callproc("open_gate")` calls it too. The link is a
  `call`, and like a table link it is only likely and needs something that shows which database the
  SQL runs on. A procedure that no `.sql` file of the code defines is the database's own, and
  nothing is linked. `EXECUTE` of PL/pgSQL runs a text and names no procedure. Not read: a function
  called inside a query, as `SELECT gate_depth(3)`, JDBC's `{call ...}`, and a command of ADO.NET
  whose text is the name of the procedure.
- **Rows in Python.** A quoted key of a row is a column of the query that gave the row:
  `row["depth"]` and `row.get("depth")`, after `cur.execute("SELECT depth FROM gates")` and
  `row = cur.fetchone()`. The row must come from a query of the same function: through `execute`
  with SQL as text or in a variable of the function, then `fetchone`, `fetchall`, `fetchmany`,
  `mappings`, `all`, `first` or `one`, a loop over the rows, or `rows[0]`. The key must be a column
  that the query names, or any column of its tables when the query is `SELECT *`. A dict that no
  query gave is no row, whatever its keys are. A query that ran inside an `if` or a loop is not
  known to be the one that ran after it, so the rows fetched there are not followed. Not followed:
  rows in a comprehension, rows that a function gives back or takes, pandas, and other languages.
- **SQL the grammar cannot read.** A file is split into statements at each `;` and at SQL Server's
  `GO`, so one statement the grammar cannot read loses only itself. Statements that no `;` ends are
  split where the next `CREATE`, `ALTER` or `DROP` starts. Brackets that only hold joins, as Postgres
  prints views, are read without them. What is left is read from the words before a name, such as
  `INSERT INTO` or `DROP TABLE`.
- **Which table.** A name is never enough, because two databases can both have a `users` table.
  Something must show which database the SQL runs on:
  - the repository defines that table itself;
  - it uses code of a repository that defines the table, such as a shared package of models; or
  - the user said which repository's database it uses.
  Otherwise the use stays unresolved, and the repository gets a question.
- **One repository, many databases.** When a repository defines a table more than once, as a schema
  for each database in folders of its own, SQL uses the one in its own file, or else the one in the
  folder nearest to it.
- **Not a use.** SQL inside the model of its own table, or a table's key to itself, uses no other
  definition of it. Code outside tests never uses a table that only tests make.
- **Sureness.** A table link is `likely`, because the code never proves which database it reaches.
- **Names.** Case does not matter, as in most databases. A schema, as in `harbor.berths`, must be the
  same when both sides give one.
- **Relations.** A foreign key, `REFERENCES docks(id)`, is a `relation`, like a relationship between
  two model classes. It points to the column too.
  A table that is a part of another, `CREATE TABLE berths_2024 PARTITION OF berths ...`, is a table
  of its own with a `relation` to the table it is a part of.
- **Columns.** A column is a symbol in its table. `CREATE TABLE` and a migration's `add_column` or
  `ADD COLUMN` define columns, and so does each field of a model, by the name it has in the
  database: SQLAlchemy's `Column("berth", ...)`, Django's `db_column` and `_id` of a foreign key,
  JPA's `@Column(name = ...)` or else the field's name in snake case, TypeORM's column options, and
  Entity Framework's `[Column("...")]`. A field that is no column, as a relationship or a property
  marked `NotMapped` or `Transient`, makes none. The columns of a parent class are the model's too.
- **Which column.** SQL that names a column with its table or alias, as `b.depth`, uses that table's
  column. A column without its table is in the innermost query that has a table with it, as SQL
  resolves it. A table whose columns are not known, as one that `CREATE TABLE ... AS SELECT` makes
  or a view, may have it, so the search stops there. A column in more than one of the tables, unless
  `USING` names it, stays unresolved with each one it may be. The name that a query gives to a
  result, as `count(*) AS n`, and the columns of a `WITH` query are not columns of a table.
- **Asking for a column.** `breaks berths.depth` finds the column in every definition of the table,
  the field of its model and the column of SQL in a schema alike, and lists them when there are
  several.

## Questions

Some addresses are only in the settings of a running system. CodeMozo never guesses them. It lists
each one as a question, with the calls that use it and the answers that fit. An address that a file of
settings already gives as a service's, as `http://signal-api:8000`, is no question, even when no route
of that service fits the call: an answer could say nothing new. Answering is optional:
without an answer the call stays unresolved and everything else still works. Answers are kept in one
small file next to the map, and a person or another program can write it:

```toml
[cargo]                                        # the repository that uses the setting
papers_url = "document-store/document-desk"    # a repository, and the path the address already has
weather_url = "outside"                        # somebody else's service
"localhost:8000" = "cranes"                    # an address that the code gives as a host alone
database = "berths"                            # the repository whose tables its SQL uses
```

## What breaks

Answers keep two lists apart:

- **Direct:** code that uses the symbol. A new name or signature can break it.
- **Indirect:** code that reaches it through something else. It may only behave differently.

Uses that could be this one, but have no proof, are a third list. They are never mixed with the others.

How the lists are made:

- A class is everything in it, and a file is everything in it.
- Code that calls the method of a parent class also uses the method that replaces it. That is `likely`.
- The search goes from user to user, the shortest way first. Each place keeps the whole way, and it is
  only `certain` when every step is.
- It does not go on from an import, from a method that replaces this one, from the top of a file, or
  from a `relation`: two database tables that name each other do not run each other.
- The line that adds a router is part of the address of every web call below it, so whatever that line
  uses reaches those callers.
- An unclear method call is listed only where the repository imports something of this one.

## The kind of change

`codemozo breaks NAME --change KIND`, and `change` of the `breaks` tool, list only what that kind of
change breaks. Without a kind, every use that can break is listed, as before.

- **rename, remove.** Every use breaks: calls, imports, references, fields that are read, SQL that
  names a table or a column, and web calls to a route. Code that calls the method of a parent class
  keeps working, because the parent's method stays, but it may behave differently. One more use
  keeps working under a new name: a web call to a route, because it names the path, and the path
  stays. Without the function the route is gone, so removing it breaks the call. An rpc and a field
  of GraphQL are found by the name of the function, so a new name breaks their callers.
- **parameters.** A new parameter that must be given, or one that is taken away. Callers break. An
  import keeps working. A place that passes the function on is not proven, because whoever calls it
  there is not known. A class is asked about as its constructor, so the places that make an object
  break. A web call to a route is not proven: the map does not hold what a call sends.
- **returns.** What a function gives back, or the type of a field or a column (`type` means the same).
  For a field or a column, every use reads or writes it, so every use is listed. For a function, the
  map does not hold what a caller does with the answer, so callers are not proven and never listed as
  broken. A class, a file or a table is refused, with a line that says to ask about a field.
- **route.** The path or the method of a route. Web calls break, in every repository. Code that calls
  the function of the route directly keeps working.
- **body.** Only the inside. Nothing breaks. The users are listed as places that may behave
  differently, and the tests that reach it are listed.

Uses that the kind spares are counted under KEEPS WORKING with the reason, and uses that only run the
code are under RUNS IT. Where the map cannot tell, the use is under NOT PROVEN. It is never moved to
the list of what breaks by a guess.

The page of `codemozo view` does not ask by kind. It answers as `breaks` does without a kind.

## The tests that reach a change

`codemozo tests NAME`, `codemozo tests --patch`, the `tests` tool, which gives the same answer, and
`tests` of the `breaks` tool list the tests that reach a change. CodeMozo lists them and never runs one.

- A test is code in a file that the map marks as a test: a folder named `tests`, `test`, `__tests__`,
  `e2e` or `spec`, or a file named as a test, such as `test_x.py`, `x_test.py`, `x.spec.ts` or
  `x.test.js`. In Go, `x_test.go` next to the code is a file of tests. In Rust, a module written under
  `#[cfg(test)]` is test code and the rest of its file is not: the map keeps these symbols in
  `test_symbol`. A file that the code takes in only for the tests, as `tests.rs` for
  `#[cfg(test)] mod tests;`, is a file of tests, and so is each file that it takes in with `mod`. A
  file that code outside the tests names too is not. A function marked `#[test]`, or the same of a
  runtime, as `#[tokio::test]`, or `#[rstest]`, is test code wherever it is written, and is kept in
  `test_symbol` too. A test that a macro of the project's own writes is not marked.
- Tests that use the thing come first. Then tests that reach it through other code, the shortest way
  first, with the whole way. Each is certain only when every step is.
- With a kind of change, a direct test is listed whether or not the kind breaks it. A test that
  breaks must run, and a test that keeps working shows that it still does.
- **The command.** CodeMozo reads `package.json`, `Makefile` and the workflows under
  `.github/workflows` of the repository when the answer is made. A script, a target or a step is
  named when its words run a known test tool, such as `pytest`, `jest`, `vitest`, `go test`,
  `cargo test` or `mvn test`, and the folder it runs in holds the test. It is shown with its file and
  line. When nothing shows a command, none is named.
- When no test reaches the change, the answer says so.

## Before an edit: one answer inside a limit

`codemozo context NAME` or `--patch`, and the `context` tool, give one answer for an assistant that is
about to edit. It is the first tool in the list, and its description says to call it once, before
the edit.

- **Short, unless asked.** An assistant reads every answer again on each turn after it, so a long
  answer costs many times its size. Without `--code` (the tool: `code`) the answer names each place
  as file and line and shows no code. With it, the definition and the lines around each use are
  shown too.

- **The order.** The name, the kind of change and the task. The definition with its exact lines. The
  uses that break, the certain ones first, each with the line before and after it. The first three
  uses that only run it, and how many more there are. Counts of what keeps working and of what is reached through the uses. What the code is tied
  to: the operation of a contract, tables, columns, settings and web calls. The twelve nearest
  tests that reach it, the rest counted by file, and their command. What is not proven, and what the code uses that the map could not resolve.
  Whether the map is older than the code.
- **The limit.** It is given in tokens. Without one it is 1500, or 4000 with the lines of code. A token is counted as 4 characters.
  This is an estimate, not the count of any one model, and the last line of the answer says the
  characters and the tokens that it has. The answer never has more characters than 4 times the limit.
- **What is cut.** Parts are added in order until one does not fit. Nothing after it is added, so the
  answer is always the most important part. A line says how many uses, tests and other things were
  left out. A long definition gets at most two fifths of the room, and says how many lines it left
  out.
- **The lines of code** are read from the files when the answer is made, because the map holds no
  code. When a file changed since the map was made, the answer says that the lines may be off. No
  line is shown twice.
- **The task** is a few words about what the assistant will do. They are shown again. A kind of
  change is read from them only when they name exactly one kind, such as `rename`, and the answer
  says that it was read from the task.
- `--json` gives the text, its size, what was left out, and every place that the text shows.

## After an edit: what the change left

`git diff HEAD | codemozo check`, and the `check` tool, answer one question after an edit: which uses
of what the change breaks did the change not edit? An assistant often changes the callers it sees and
leaves the ones in another file or another repository. The check is the second tool in the list.

- **The change** comes as patches, as `git diff HEAD` prints them. For a change in several
  repositories, the patch of each one follows the other in one text. A patch does not name its
  repository: a file that only one repository has is of that one, and a path that several have, as
  `main.go`, is of the one whose file has the lines of the patch.
- **What counts.** Only the kinds of change that break a use: removed, a new name, parameters,
  another type given back, and a first line whose change the text does not show. A change inside
  is counted and not listed.
- **Left or done.** A use is done when the change edits its line. Every other use is left. The
  answer says whether it is in a file that the change does not touch, or in a file of the change on
  a line that it leaves. This is counted by line, so a call whose arguments stand on the lines below
  its name can be listed as left when only those lines changed.
- **What may break.** For a function that gives back another type, the map proves who calls it
  and not who reads the part that changed. Those callers are listed apart, as uses that may
  break. One of them is looked at, and only counted, when the change edits another line of its
  function. In tests they are only counted, because many tests call the same thing.
- **A repository that gave no patch.** `git diff HEAD` in one repository says nothing of an edit in
  another one. So a use in a repository with no patch is called left only when its file is as the
  map has it. When the file changed after the map was made, the change may have edited the use.
  It is listed apart, under NOT SEEN, with the repository whose patch is missing, and it is not
  counted as left.
- **The answer is short.** The places of one file stand on one row, as the file and its lines.
  Code comes first and tests last. Twelve rows are listed and the rest are counted; `--all` lists
  them. When nothing is left, the answer is one line. Uses of a name that only may mean what
  changed are counted in one line, and `breaks` lists them.
- **The map must be of the code before the change.** So the map is not made again between the edit
  and the check. When the map has the change already, the answer says that it could not check.
- CodeMozo reads the patch and never runs git.

## Search: the places that a few words name

`codemozo search "remove slip"`, and the `search` tool, are for the time before a name is known.
The other answers need a name. This one finds it.

- **It finds words, not meaning.** No model reads the code. The same question gives the same
  answer every time, and the first line of the answer says how the places were found.
- **Where the words are looked for.** In the name of each thing, in the path of its file, in the
  route that it serves, in the name of its table, and in the first line of its comment. A name is
  cut into its words, so `readShip` and `read_ship` are both `read` and `ship`. The ending of a word
  is cut too, so `removed` and `remove` are one word.
- **Other words for the same thing.** A short list in the code says that `delete`, `remove` and
  `destroy` are used for one thing, and so on. A place found through that list counts for less,
  and the answer says which word of the code it was.
- **The order.** A word that few places have counts for more than a word that many have. A place
  that has more of the words stands above one that has fewer. Then what the map knows: a place
  that serves a route, that a queue or a web call reaches, or that a config file starts stands
  above a helper; code stands above its tests; what much code uses above what nothing uses.
- **The answer is short.** Eight places, each one line as file and line, and no more than two of
  one file. `--all` lists every place and says which words each one has.
- **What the map keeps for it.** A table `note` with the first line of each comment that a reader
  gives, and each route as the code writes it, with the prefix of its router. No link is made
  from this text, and no other table changes.

What it does not do:

- It does not find a place whose words are all different from the words of the question, as
  `can_access` for "allowed to see". That needs a model, and is not built.
- Only the readers that already keep the comment of a function or a class give it: Python, Rust,
  PHP and Ruby today. The other languages give names, paths, routes and tables.
- A route is shown as its own line of code writes it, without the prefixes that other files add.

## A whole change

`codemozo breaks --patch` answers about a change instead of one name, for the person who reviews a
merge request. The change is a patch in the unified format: `git diff main...HEAD` for the commits of
a branch, `git diff HEAD` for the working folder, or a file. CodeMozo reads the patch and never runs
git. The `breaks` tool takes the same text as `patch`.

- **What a change touches.** The old lines of each hunk are looked up in the map. The smallest
  function, class, field, setting, column, table, operation or command around a changed line is
  touched. Lines outside all of them, such as imports, touch nothing.
- **Removed.** Every line of the thing is taken out and its name is not written again in the added
  lines of the file. A class that is taken out whole stands for everything in it. A deleted file, and
  a file that gets another path, is removed as a whole: whoever imports it breaks.
- **The first line is compared.** The old and the new line with the name are read as text, without
  comments and spacing. The name changed: every use breaks. A parameter was added without a value, was
  taken away, changed its place or lost its default value: callers break. A parameter was added with a
  value, or got a default value: callers keep working. In JavaScript a caller may leave any parameter
  out, so a new parameter breaks no caller there. A parameter got another type in a language that
  checks types, or another name in a language where a caller may pass it by name: the text does not
  show whether a caller still fits, so it stays "first line changed". Only what it gives back changed: what reads it may break. Only a comment, spacing, a type
  hint in Python, also of what the function gives back, or `var` to `const` changed: no use can see it, and the thing is only named. When
  the two lines cannot be compared, as when the parameters go over lines that the patch does not
  show, or when the patch puts several declarations in the place of one, as `@overload` does, it
  stays "first line changed" and every use is listed.
- A line that sets a field is a change of the field and of the function around it.
- **Changed inside.** Only other lines changed.
- **The answer.** Each of these gets the answer of `breaks`: direct uses by repository with their
  proof, indirect places and tests counted by repository, and uses that are not proven. The worst kind
  comes first. Things that nothing uses are only named. New files are counted: nothing can use them
  yet.
- **Which code the map is of.** The map must be of the code before the change. For each file the old
  lines of the patch must be in the file that the map read, which the map knows by its hash. When the
  working folder has the change already, the change is taken out again in memory, and the result must
  have that hash. When the map already has the change, the new lines are used and the answer says that
  what was removed is no longer in the map. Anything else is listed under NOT CHECKED, and its lines
  may be off.
- **Which repository.** The paths of a patch start at the top of one repository. It is the one named
  with `--repository`, else the one that the working folder is in, else the only one that has files at
  these paths.
- A patch that Codex writes for `apply_patch` has no line numbers. Its old text is found in the file,
  and everything it touches counts as changed inside.

## Speed

The linker follows names through every file up to six times, and what it learns in one file changes
what it finds in the next. So the order of the files is part of the result: reading them in the
opposite order changes the maps of 11 of the 41 folders of public code that the maps are checked on.
For that reason the files are not linked at the same time on several cores, and nothing is linked
again in part. The time comes down in ways that cannot change a link: a quicker hash for the tables
of the linker, a quicker allocator, and names around a function that are shared until one of them
changes, instead of copied for each function. `CODEMOZO_TIMES=1 codemozo index ...` prints where the
time goes.

## Reading only what changed

- `codemozo index` keeps the facts of each file next to the map, in `codemozo.db.facts`. The key of a
  file is the hash of its text, its path, its repository, the version of CodeMozo, and everything
  outside the file that its reader depends on: the modules of Go, the macros of C and C++, the
  targets of Swift, the classes that Apex knows. A file with the same key is not read again. The key
  also holds a number of the build, which changes with any change to the code of CodeMozo, to a
  grammar or to a dependency, so that a new reader never gets the facts of an old one.
- Only one `codemozo index` writes a map at a time. It holds a lock on an empty file next to the map,
  `codemozo.db.lock`, and a second run waits for the first. The system frees the lock when the program
  ends. The new map is written to a file of its own and takes the place of the old one only when it is
  complete, so a program that reads the map never sees half of one.
- The kept facts hold strings of the code, which the map does not. The file is for the computer that
  made it, and `.gitignore` leaves it out.
- The links are then all made again, from the kept facts and the new ones. Linking only what a change
  can reach is not done, because the result of the linker depends on the order of the files, and no
  smaller unit was found that is provably right. So an update saves the time of reading, not the time
  of linking.
- The rule that is tested: the map of an update is the map of a full read, row for row. A test walks
  an invented repository through an edit, a new file, a deleted file, a new name for a file, and a
  change of a Compose file, of `.env`, of a contract, of a C header and of `go.mod`.
- `codemozo index` with no folder reads the folders of the last time. `--read-all` reads everything and
  keeps nothing, and neither does a later refresh or the tool `index`, until the command runs without it. A kept file that cannot be read, or that another version of CodeMozo wrote, is started
  again.
- A map, a page or a file of kept facts is replaced only when CodeMozo made the one that is there. A
  file of somebody else stays as it is: `index` and `view` stop when it is in the place of the map or
  the page, and `index` keeps no facts when it is in their place.

## An old map

- The map keeps the path of each repository, the size and time of every file it depends on, and the
  hash of every file of code. To find out whether the code changed, CodeMozo walks the folders and
  compares sizes and times. It opens a file only when its time changed and its size did not, to see
  whether the text is really different. Nothing is parsed.
- When something changed, `breaks`, every tool of the MCP server and the hooks say so before the
  answer: how many files changed, are new or are deleted, in which repositories, which repositories
  are new or gone, and whether the answers changed. Answers in JSON carry the same under `map`.
- They only warn, and do not make the map again by themselves. An update links everything again, which
  takes seconds on a large folder, a hook must answer at once, and writing the map while another
  program reads it would change answers under it. The warning says how to update.

## Status

`codemozo status`, and the `status` tool, say in a few lines how far to trust the map: when it was made
and by which version, whether the code changed since, the repositories, the files by language and
format, the links that are certain and likely and by kind, the unresolved uses with their five most
common reasons, and how many questions wait for an answer. `--json` gives the same numbers.

## The view

One file holds the page and the whole map, so it works offline and can be sent like a document. Its
security policy blocks every request to the network. Every name from the map is written as text, never
as HTML.

The map is packed inside the page, as zlib in base64, and the browser unpacks it when the page opens. That
makes the page about six times smaller for a large project. A browser from before 2023 may not be able to,
and then the page says so.

- The page opens with a question: "What do you want to change?". Typing a name finds a function, a
  class, a file, a table, a column, a setting, an operation of a contract, a package or a repository.
  A table is also found by the name of the class that it is. Choosing one opens its answer.
- "What breaks" is the first tab of everything. It shows the same lists as `codemozo breaks`, with the
  same numbers: the uses that can break and the places that may behave differently, each grouped by
  repository, with certain rows before likely ones; the tests that reach it, apart from code; and the
  uses that are not proven. Each row keeps its proof under "Why".
- "Connections" is the second tab: what it uses and who uses it, under a heading for each family of
  links.
- A repository has the same two tabs. Its answer counts only the uses from other repositories. To
  follow a change further, the reader opens the file or the function that changes.
- A file that is not code, as a list of settings, has no answer of its own. Its page lists the things
  in it, and each of them has one.
- The 15 kinds of link are shown as 8 families: code, web calls, tables and columns, contracts,
  settings, programs that a config line starts, queues and topics, and packages. Each family has one
  name, one colour with its own kind of line, and a switch that hides it. A new kind that has no
  family yet is shown as code, so it is never lost.
- The page never draws everything at once. The map of all repositories is below the question. With
  many lines, each one is faint until the reader points at a repository. A web call that a shared
  package makes is drawn to the repository that asked for it, because that is who breaks.
- In a narrow window there is no room for lines. The columns go below each other, and each
  repository of the map says its links in words.
- The page works out "what breaks" by itself, so the rules are written twice: in `src/breaks.rs` and in
  `src/view/graph.js`. A test compares both for every symbol of the invented repositories: the lists,
  and the numbers above them.

## Accuracy

Scoring is strict. A link that is not in the right answers is wrong, even when the file it points to
is loaded by the user's file.

## Not read yet

A constraint written before the columns of `CREATE TABLE`, after which the grammar
loses the columns, and a column's name outside SQL where no query of the same function gave the row,
as the key of a dict that is built by hand.
