# Invented repositories

Each folder here is a *world*: a set of small invented repositories that are read together.

A line that uses something from the world ends with its right answer:

```python
from app.service.x import Thing   # => import app/service/x.py::Thing
thing = Thing()                   # => call app/service/x.py::Thing; call app/service/x.py::Thing.__init__
helper()                          # => call ::helper
raise NotFound("x")               # => call harbor-kit:harbor_kit/errors/not_found.py::NotFound
thing.save()                      # ??
```

In Ruby, Bash, R, PowerShell, Elixir and Julia files the mark is a `#` comment too, in Lua, Haskell and Elm a `--` comment, in Erlang a `%` comment, and in OCaml `(* => ... *)`. In TypeScript, JavaScript, C#, Java, Kotlin, PHP, Apex, Go, Rust, C, C++, PowerBuilder, Swift, Scala, Dart, Zig, Groovy, Objective-C and F# files the mark is a `//` comment: `ship.sail();  // => call ::Ship.sail`.
In Razor views (`.cshtml`, `.razor`) it is an HTML comment, `<p>@Ship.Name</p>  <!-- => field ::Ship.Name -->`,
and a `//` comment inside `@{ }`, `@code { }` and `@functions { }`.

- `=>` lists every link that must be found on that line, separated by `;`.
- A target is `path::Name` in the same repository, `repository:path::Name` in another one,
  `::Name` in the same file, and a path alone for a whole module.
- `??` means the use must be reported as unresolved.
- A line with no comment must have no links. An extra link there is a wrong link.

A few rules:

- Making an object links to the class, and to `__init__` (`constructor` in TypeScript) when it is
  written in the code.
- `with Thing()` calls `__enter__` and `__exit__`.
- A web call belongs to the line where the full path is known. When a helper gets the path or the
  address from its callers, each caller has the link.
- An address that the code sets to an outside host is no use of ours, so it needs no mark.
- In JavaScript and TypeScript, `fetch`, axios and Angular's `HttpClient` make web calls. A path alone,
  as `fetch("/api/holds/1")`, goes to the address of the page, which the code does not say: the user can
  answer it as `page_address`.
- A page that reads a field of what a web call answered has the mark `field` on the line of the read, to
  the field of what the route answers: `return <p>{gangway.name}</p>;  // => field
  gangway-api:app/main.py::GangwayOut.name`. So does a read through a state that keeps the answer, as
  React's `useState`. A read of a state that is set from several web calls, or in a way that is not
  followed, is `??`.
- A route of Flask is marked as one of FastAPI. A prefix that `register_blueprint` gives comes in the
  place of the blueprint's own. A call to a path that only `/<path:rest>` fits is `??`, and so is a
  call that only fits a route which another test set on the app of a fixture.
- A constructor does not override the one above it, because nobody calls it through the parent.
- In C#, an attribute like `[Audited]` calls the class `AuditedAttribute`, and a class split into
  partial parts is the part in the first file by path.
- A Razor view is a class: `Show.cshtml` is `Show_cshtml`, and a component `ShipCard.razor` is the
  class `ShipCard`, one with its `ShipCard.razor.cs`. `@model Ship` gives it the field `Model`, and
  `@inject` and `@code` give it fields and methods. What `_ViewImports.cshtml` or `_Imports.razor`
  gives is linked there, once, and not in each view. `<ShipCard Ship="..." />` uses the class
  `ShipCard` and sets its field `Ship`.
- In Java, a class that has a parent and no constructor has the one Java gives it, which calls the
  constructor of the parent. A record's header is its constructor. A method that takes other
  parameters than the parent's overloads it and does not override it. `super.label` reads the
  parent's field.
- In PHP, the traits a class uses are its parents, and their methods come before those of the class
  it extends. After `$x instanceof Ship &&`, and inside `if ($x instanceof Ship)`, `$x` is a Ship.
  An anonymous class is named `Parent$line`, after the class it extends and its line.
- In Apex, a name may be written in any case: it means the class or method declared with that name.
  A trigger is a function named after the trigger. A property whose `get` or `set` runs code is a
  function of the class, and reading it is a use of that function.
- In Go, an embedded type is a parent. `T{...}` and `new(T)` make a `T`: the first calls the class,
  the second only names it. In a case of a type switch the value is of that case's type, and in
  `default` of the type it was declared with. A method that another file of the package declares
  belongs to its type all the same.
- In Kotlin, a companion object's members belong to its class: `Sail.Companion.of` is `Sail.of`. A
  property is a field, also when it has a `get()`; its `get()` and `set()` are the methods `getSize`
  and `setSize`, as Java sees them, and Java's `sail.getName()` uses the field `name`. Extensions of one
  name on other types share one name, as `rig`. Inside `apply`, `with` and `run` the object is `this`,
  and inside `let`, `also` and `forEach` it is `it`. After `x is Ship`, and in `is Ship ->` of a `when`,
  `x` is a Ship. An extension property, as `val Mast.stay`, gives its value; where an extension function
  has the same name, a call calls the function. `super.length` reads the parent's property. A private
  extension inside an object is out of reach of the code outside it. An extension of a type that the
  code does not define, as `Iterable<T>.tally()`, is one of each class of the code that names that
  type as a parent, as `Fleet : Iterable<Sail>`.
- In Scala, an `object` is a class whose members belong to the class itself, and the members of a
  companion object belong to its class: `Tug.of` is a method of the class `Tug`. Each parameter of a
  class is a field that its methods read. The code in the body of a class runs in its constructor,
  `constructor`, and `def this(...)` is another constructor. A `def` without parameters, as
  `def size: Int`, is read as a property: `tug.size` uses it. In a `case` of a `match`, `t: Tug` says
  that `t` is a Tug, and `Crate(w)` names the class `Crate`. An `extension (t: Tug)` adds its methods to
  `Tug`, and so does an `implicit class Towing(val tug: Tug)`, whose methods still read the field `tug`.
  An anonymous class, as `new Vessel { }`, is named after its parent and its line: `Vessel$14`. The code
  in the body of an `object` that has no parameters runs in `initializer`. A `package object tug` adds
  its members to the package `harbor.tug`, its `val` and `type` names too: with `type Towline[+T] = Line`,
  a `Towline[Int]` is a `Line`. An operator is a method, as `a ++ b` calls `Line.++`.
- In Rust, a module written inside a file, as `mod rigging { }`, is part of the file, and what it
  holds is named after it: `rigging.Line`. `T { .. }` calls the type `T` and sets its fields, and a
  pattern that takes a value apart, as `Line::Tow(ref hull, _)`, names the variant and reads its
  fields `0`, `1`. A tuple variant is a class inside its enum, whose parent is the enum. An `impl`
  block adds its methods to the type; one for a type of another file keeps its own place, and
  `impl Knot for Hull` makes `Hull` inherit `Knot`. A trait's method called on a type from outside,
  as `"bow".tie()`, is the trait's. `mod x;` uses the module `x` only, also where a function of
  the same name is around. What `#[cfg(windows)]` or `#[cfg(target_os = "macos")]` turns off is
  not read: the map is the one of a 64-bit Linux build.
- In Ruby, a class or module opened in many files is one class, kept at the first file by path that the
  repository sees. A repository sees its own files and the gems of the others: their files in a `lib`
  folder that is in no `spec`, `test` or `examples` folder. A method of the class itself, `def self.make`
  or one inside `class << self`, is named `self.make`. `include Rigging` makes the module a parent;
  `extend Builder` uses the module, whose methods become methods of the class itself, and
  `module_function` does that for the module's own methods. `attr_reader :name` makes the method
  `name`, and `alias_method :weigh, :size` a method `weigh` that calls `size`. `Ship.new` calls the
  class, and `initialize` when it is written in the code. A method written outside any class can be
  called from any code. The code in `Class.new(Hull) do ... end` runs on a new kind of hull.
- In C, `#include` imports the header beside the file, or else the one of that name in the repository,
  or else in another repository. A function declared in a header, or with `extern` in a file, is the
  function that defines it with code; a `static` one only its own file sees. A function that no header
  declares is the one of the repository, or of a library whose headers the file includes. A macro that
  takes arguments is a function and one that does not a variable, and one that stands for words of C,
  as `#define local static`, is read through. `typedef struct hawser { ... } hawser_t` makes `hawser_t`
  another name of the class `hawser`, whose fields are its members, and a pointer is what it points to.
- In C++, a name is looked up in the namespaces around it, innermost first, then through the
  `#include`s and `using namespace` directives of the file, and `a::b::f` is `f` in namespace `a::b`. A
  member function written outside its class, as `int Drum::haul()`, is where its class's declaration
  of it leads, and the one that overrides. Making an object calls its constructor; when that is
  written in another file than the class, the class is only named. `Drum::make()` calls the
  function and names no class, and `PowerDrum() : Drum(1)` calls the parent's constructor.
  `std::unique_ptr<Drum>` and `std::vector<Drum>` hold drums.
- In Objective-C, `#import` is C's `#include`, and a header `.h` is Objective-C in a repository with more
  `.m` and `.mm` files than C and C++ files. `@interface Davit : NSObject <Lowering>` declares the class
  `Davit`, whose parents are `NSObject` and the protocol `Lowering`; its properties and instance variables
  are fields. A method is named by its whole selector, as `lower:by:`. `@implementation Davit`, a class
  extension `@interface Davit ()` and a category `@interface Boat (Rigging)` are parts of the class, and a
  method that the class only declares is the one that a part writes with its code. `[davit lower:3]` calls
  `lower:` and `[Davit davitWithBoat:b]` a method of the class itself; `[Davit alloc]` and `[Davit new]`
  call the class, and `[super lower:feet]` the method of the parent. `davit.boat` reads the property
  `boat`, also when the code writes its getter, as `- (NSInteger)feet`. A name alone, as `lifeboat`, or
  `self->lifeboat`, is an instance variable, and never the method of that name. `Boat<Lowering> *` is a
  boat with the methods of `Lowering` too. `typedef NS_ENUM(NSInteger, DVTState)` is an enum whose constants are names of the file.
- In Dart, `import 'package:ferry_kit/ferry_kit.dart'` is the file `lib/ferry_kit.dart` of the package
  that a `pubspec.yaml` names `ferry_kit`, in the same repository or in another one. An import is
  linked as the whole file, and `show Ferry` as the name, at its definition: `export` and `part` pass
  names on, and a file that is `part of` a library sees all that the library sees. The unnamed
  constructor is `constructor`; a named one, as `Ferry.small(...)`, is called by that name alone, and
  `: this(...)` and `: super(...)` call the constructor they name. `this.decks` in the parameters
  writes the field, and `super.name` calls the parent's constructor. A getter is read as a property
  (`ref`). A mixin's `on` type is a parent. A member of an extension, as `route.time`, is the
  extension's, and its code names the members of the object without `this`. After `x is NightFerry`,
  and in `case NightFerry night:`, the value is a NightFerry.
- In Swift, a module is the folder of a SwiftPM target, as `Sources/JettyKit`, or the folder that the
  target's `path:` names in `Package.swift`, as `Sources/Cleats` for `JettyCleats`. Its files see each
  other's names without an import, and `import JettyKit` sees them from another module. `init` is the
  constructor: `Boat(name: "x")` calls `Boat` and `Boat.constructor`, and a struct with no `init` in the
  code only the class. An `extension` uses the type and adds its members to it. In the type's file
  they are the type's, and in another file they keep the place of that file, as Rust's `impl` blocks do.
  Its members count only in the files that see its module. `extension Ship: Mast` makes `Ship` inherit
  `Mast`. An extension of a type that the code does not define, as `extension Sequence`, adds its
  members to each type of the code that names that type as a parent, and to the types below it:
  `queue.tally()` for a `struct Queue: Sequence`, and `expectTied(...)` in a class that is an
  `XCTestCase`. In a method, a name that the class does not have can be such a member. A method that
  a protocol asks for is overridden by the one of a type that has the protocol. A
  property with code, as `var weight: Int { ... }`, is a function of the type, and reading it is a use
  of that function, as in Apex. A stored property is a field. A case of an enum is a field, and `.low`
  is the case of the type that the code says is there: of the variable, of what the function gives
  back, of the other side of `==`, or of the value of a `switch`. A case that holds values, as
  `case tied(Boat, to: Post)`, is a class inside the enum: `.tied(boat, to: post)` calls it, and
  `case .tied(let boat, _)` uses it and gives `boat` the type of the value. A closure that names no
  parameters gets `$0` and `$1`. `Package.swift` describes the package and is not read.
- In Groovy, code finds classes by package, as in Java, and the two see each other. A field written
  without `private`, `protected` or `public` is a property, and `crate.name` reads the field. A `trait` is
  a parent, as an interface is, and a case of an enum is a field. `new Manifest(port: 'north')` makes the
  object and sets the fields it names. A closure that names no parameter gets `it`, and `each`, `find`,
  `collect` and Groovy's other methods of a list give it the things of the list. `a*.lash()` calls `lash`
  on each thing of `a`. A method written at the top of a script, as `scripts/unload.groovy`, belongs to
  that file only, and so do the statements there. A `.gradle` file is a script too.
- In Elixir, a module is named in full, as `Wharf.Ship`, wherever it is defined, and a module inside another
  one is named after both. A function is named with how many arguments it takes, as `sail/1`, and a default
  `\\ 10` makes one more that leaves the argument out. Its clauses are one function, where the first one is.
  `alias`, `import`, `require` and `use` link to the module, and `use` also calls its `__using__/1`; what
  `use` brings in is not known, and a call of it links nothing. `import Rope, only: [coil: 1]` also links to
  `coil/1`. `x |> f(y)` calls `f/2`. `%Ship{...}` makes a ship and sets its fields, and `%Ship{} = ship` in a
  pattern names the class and says that `ship` is a Ship. `&Ship.label/1` passes the function. `@behaviour
  Dock` and `defimpl Floats, for: Ship` make a parent, and the functions of `defimpl` take a ship first.
  `defdelegate` calls the function it names. A function inside `describe`, or inside `if` or `for` at the top
  of a module, is the module's own. A module of another repository is found when its `mix.exs` names the
  package that this one asks for.
- In Lua, `require("wharf.boat")` is the file `wharf/boat.lua` or `wharf/boat/init.lua`, under a folder
  such as `src/` or `lua/`, of the same repository first. It gives what that file returns:
  `local Boat = require("wharf.boat")` is the class `Boat` that the file returns, and the import is
  `Boat`. A file that returns a table written in place, as `return { high = high }`, is the whole file,
  and the keys are its names. A table that gets functions, as `function Boat:weigh()`, is a class:
  `self` is its object, and `function Boat.new()` is a function of the class itself.
  `setmetatable({}, Boat)` makes an object of `Boat`, and `setmetatable({}, { __index = Boat })` a class
  whose parent is `Boat`. `self.name = x` in a function of the class adds the field `name`, and so does
  each key of a table that `setmetatable` makes an object. The annotations of the Lua language server
  give types: `---@param boat Boat`, `---@return Boat` and `---@type Boat`.
- The shallow tier (Haskell, OCaml, Bash, R, PowerShell, Zig, Erlang,
  Elm, Julia, F#) links a call only to a definition of the same file that the code
  there sees: one around it or at the top of the file, unless a parameter or local name hides it. Code
  in a class or module names its members without `self` in OCaml, Zig,
  Erlang and Julia. `self.f()` is a member of the class around, and `M.f()` one of the class or
  module `M` of the file. Any other call of a name that the code defines is unresolved. An import is
  the one file whose path ends with what it names, as `stats/helpers.R` for `source("stats/helpers.R")`.
- A DataWindow of PowerBuilder (`.srd`) has its marks after the `)` that ends its `table(...)`, as a
  `//` comment. Its SQL stands on one line there, so that the mark is on the line of what it names.
- A procedure of a `.sql` file is named as a function, `sql/procs.sql::open_gate`, and a call of it is
  a `call`. A table that is a part of another has a `relation` to it.
- In PowerBuilder, a control or menu item is a class inside its object, named by the object alone,
  as `w_main.cb_ok`: `w_anc`cb_ok` is the control `cb_ok` of `w_anc`. Functions and events are methods,
  and overloads share one name, so a call of another overload is no link. `create X` calls the class
  `X`. `Open(w_main)` and `TriggerEvent("ue_x")` call the event they name. A name in any case means
  the one declared. A library sees the libraries of the targets (`.pbt`, `.pbproj`) that list it.

Kinds: `import`, `call`, `ref` (passed as a value, type hint, decorator, constant), `relation` (a field
or a foreign key that says how two database tables belong together), `table` (SQL that uses a table, or
the model class that is the table), `column` (SQL that uses a column: the column of `CREATE TABLE` or of
a migration, or the field of the model class), `inherits`, `overrides`, `web`, `field` (a read or a write
of a field of a class, or of a property in C#), `setting` (code that reads a setting, to each place that sets
it for that code), `contract` (a route, to the operation of a contract that it serves), `runs` (a line of a
config file that starts a program, to the file of the code that it starts), `queue` (code that puts a job
in a queue or sends a message, to the function that handles it), `package` (a line that asks for a
package, to the manifest that names the package).

A setting of a `.env` file is `.env::LOG_LEVEL`, one of a Dockerfile `Dockerfile::LOG_LEVEL`, one of Spring
`src/main/resources/application.yml::buoy.max-depth`, one of .NET
`src/Quay.Api/appsettings.json::Berths:Count`, one of a Docker Compose service
`docker-compose.yml::lantern-app.LOG_LEVEL`, one of a Kubernetes container
`k8s/signal-api.yaml::signal-api.SIGNAL_DEPTH`, and one of a ConfigMap
`k8s/signal-api.yaml::signal-config.SIGNAL_SHADE`. A setting counts for code by the rules of
`src/settings.rs`: a `.env` file for the code in its folder and below it, and a Compose service for the code
it is built from, the folder of its `dockerfile` when that is in a folder of its context. A field of a
pydantic settings class reads the setting of its name, in any case, after the class's `env_prefix`. A Spring
file counts for the code of the module around `src/main/resources`, and .NET's `appsettings.json` for the code
in its folder. Spring and .NET find a setting by their own names: `SHIPS_MAXLOAD` is `ships.max-load` for
Spring, and `Berths__Depth` is `Berths:Depth` for .NET. A program's settings count for the projects that its
project refers to too, as `Quay.Clock` for `Quay.Api`. A Kubernetes container counts for the code that its
image is built from, by a Compose service with `image:` and `build:` or by Skaffold, and gets the settings of
each ConfigMap that its `envFrom` names.

A config file whose comments start with `#`, as a Dockerfile or a Docker Compose file, has marks for the
commands that it starts: `command: python app/main.py  # => runs lantern-app:app/main.py`. In a Dockerfile
a `#` after a command is part of the command, so the mark is a line of its own above it:

    # => runs app/main.py
    CMD ["python", "app/main.py"]

The target is the file, with no name after its path. A command names a file by its place in the image.
The place is found in the code through `WORKDIR` and `COPY`, and through the folder that the image is
built from: the `context` of a Compose service built with that Dockerfile, or else the Dockerfile's own
folder, which is only likely. A program that is no file of the code, as `uvicorn` or `redis-server`, gives
no link and no `??`. A file that `python` or `node` should run and that is not at that place in the image
is `??`.

JSON has no comments. In `package.json` a mark is a key that starts with `//`, on the line above the
command, with a note as its value: `"//start => runs src/main.ts": "why",`. The word after `//` only
keeps the keys apart. A script runs in the folder of its file, so its path is a path of the code. A
file in a folder that is not in the code, as `dist`, gives no `??`.

The settings of config files have no marks.

A package is named by its name and its version as the file writes it: `pyproject.toml::latch-kit 1.4.0`.
The mark stands on the line that asks for the package, in a `requirements.txt`, a `pyproject.toml` or a
lock file: `latch-kit==1.2.0  # => package latch-kit:pyproject.toml::latch-kit 1.4.0`. In `package.json`
and `package-lock.json` it is a key that starts with `//`, on the line above. A package that no manifest
of the repositories names has no mark, and one that two manifests name is `??`.

An operation of an OpenAPI contract is its method and its path as the contract writes them:
`openapi.yaml::GET /manifests/{manifestId}`. A route serves it when the route is in the same repository and
has the same method and the same whole path, with the contract's base path before it; the names of the
parts in braces may differ. The mark `contract` is on the line of the route. A web call goes to the route
when one is known, and to the operation only when no route of the code serves it, as for a service in
Spring, whose routes are not read.

A client that orval writes from a contract is not in the code. A call of one of its functions, as
`useReadLamp(1)`, is a web call to the operation that orval names it after: it goes to the route that serves
the operation, or else to the operation.
The clients of hey-api and openapi-generator are marked the same way. A function of a copy of an
openapi-generator client that is kept in the repository has the mark `web` on its own line.

An rpc of a `.proto` file is `ship.proto::ShipService.GetShip`, and a field of a message is
`ship.proto::Ship.ship_id`. The function that answers an rpc has the mark `contract` on its line. A call of
an rpc has the mark `web`: to the function that answers it when exactly one does, and else to the rpc. In
Go, a read of a field of a message has the mark `field` to the field of the contract, next to the mark
for the code that protoc wrote.

A field of a GraphQL schema is `flags.graphqls::Query.flags`. The function that answers it has the mark
`contract`. A document has its marks after a `#`: `web` on the line of a field of `Query`, `Mutation` or
`Subscription`, to the function that answers it when exactly one does, and else to the field, and `field`
on the line of each field it picks inside.

Inside SQL that a string holds over many lines, the mark is in an SQL comment, so that the SQL stays
whole: `WHERE s.rank = %(rank)s  --  # => column ::Sailor.rank`.

A field is where its class declares it. In Python, TypeScript, JavaScript and PHP, a method that sets
`self.x` or `this.x` declares `x` too, if the class does not, and that first place is no use of it. In C#,
Java and Go a function sets only the names it declares: `Name = x` in a constructor sets the field.

`harbor.answers.toml` holds what a user could answer about addresses that are not in the code. The tests
score the links without it, and then check what changes with it.
