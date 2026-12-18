// The Dart judge: what the Dart analyzer says each name means. It parses and type-checks only. It
// never runs `dart pub get`, builders or build hooks, and never runs the code it reads.
//
// Writes defs.tsv (file, name, kind, line, start, end), refs.tsv (file, line, column, name, kind,
// outermost function, meaning) and bases.tsv (class, parent). A meaning is file::Name for code in
// the corpus, "outside" for the Dart SDK and for code that is not in the corpus, "value" for a
// local or a parameter, and empty when the analyzer does not know.
//
// The analyzer finds the packages of the corpus in a package_config.json that the judge writes in
// memory, beside each pubspec.yaml: every package of the corpus, by the name in its pubspec.yaml.
// Nothing is written to the corpus. A package that is not in the corpus is not found, and the
// names it gives are unknown.
//
//     judge /corpus /out

import 'dart:convert';
import 'dart:io';

import 'package:analyzer/dart/analysis/analysis_context.dart';
import 'package:analyzer/dart/analysis/analysis_context_collection.dart';
import 'package:analyzer/dart/analysis/results.dart';
import 'package:analyzer/dart/ast/ast.dart';
import 'package:analyzer/dart/ast/token.dart';
import 'package:analyzer/dart/ast/visitor.dart';
import 'package:analyzer/dart/element/element.dart';
import 'package:analyzer/diagnostic/diagnostic.dart';
import 'package:analyzer/file_system/overlay_file_system.dart';
import 'package:analyzer/file_system/physical_file_system.dart';
import 'package:analyzer/source/line_info.dart';

late String corpus;
late IOSink defs, refs, bases;
final counts = <String, int>{};

/// Each definition, by file and the place of its name
final defsAt = <String, Map<int, String>>{};

String rel(String path) => path.substring(corpus.length + 1);

/// How far a folder is from being the package itself: copies in tests and examples come last.
int rank(String dir) {
  final parts = rel(dir).split('/');
  final copy = parts.any((p) => RegExp(r'^(test|tests|example|examples|fixtures?|testdata|test_data)$').hasMatch(p));
  return (copy ? 1000 : 0) + parts.length;
}

Future<void> main(List<String> args) async {
  corpus = Directory(args[0]).resolveSymbolicLinksSync();
  final out = Directory(args[1])..createSync(recursive: true);
  final files = <String>[];
  final pubspecs = <String>[];
  void walk(Directory dir) {
    for (final f in dir.listSync(followLinks: false)) {
      final name = f.path.split('/').last;
      if (name.startsWith('.')) continue;
      if (f is Directory) walk(f);
      if (f is File && name.endsWith('.dart')) files.add(f.path);
      if (f is File && name == 'pubspec.yaml') pubspecs.add(f.path);
    }
  }

  walk(Directory(corpus));
  files.sort();

  // The packages: each folder with a pubspec.yaml, by its name, with the language version that
  // its lowest Dart SDK gives
  final packages = <String, String>{};
  final versions = <String, String>{};
  final names = <String, String>{};
  for (final path in pubspecs) {
    final dir = File(path).parent.path;
    final text = File(path).readAsStringSync();
    final name = RegExp(r'^name:\s*(\w+)', multiLine: true).firstMatch(text)?.group(1);
    final sdk = RegExp(r'''^\s+sdk:\s*['"]?(?:\^|>=)?\s*(\d+)\.(\d+)''', multiLine: true).firstMatch(text);
    versions[dir] = sdk == null ? '3.0' : '${sdk.group(1)}.${sdk.group(2)}';
    if (name == null) continue;
    names[dir] = name;
    final old = packages[name];
    if (old == null || rank(dir) < rank(old)) packages[name] = dir;
  }
  String config(String dir) {
    final own = {...packages};
    if (names[dir] != null) own[names[dir]!] = dir;
    return jsonEncode({
      'configVersion': 2,
      'packages': [
        for (final e in own.entries)
          {
            'name': e.key,
            'rootUri': Uri.directory(e.value).toString(),
            'packageUri': 'lib/',
            'languageVersion': versions[e.value] ?? '3.0',
          },
      ],
    });
  }

  final provider = OverlayResourceProvider(PhysicalResourceProvider.INSTANCE);
  for (final path in pubspecs) {
    final dir = File(path).parent.path;
    provider.setOverlay('$dir/.dart_tool/package_config.json', content: config(dir), modificationStamp: 0);
  }
  final collection = AnalysisContextCollection(
    includedPaths: [corpus],
    resourceProvider: provider,
    sdkPath: Platform.environment['DART_SDK'] ?? '/usr/lib/dart',
  );

  // A file that its package's analysis_options.yaml excludes is read all the same, in the context
  // of the folder around it.
  AnalysisContext contextOf(String path) {
    try {
      return collection.contextFor(path);
    } on StateError {
      final around = collection.contexts.where((c) => path.startsWith('${c.contextRoot.root.path}/')).toList()
        ..sort((a, b) => b.contextRoot.root.path.length - a.contextRoot.root.path.length);
      return around.first;
    }
  }

  defs = File('${out.path}/defs.tsv').openWrite();
  refs = File('${out.path}/refs.tsv').openWrite();
  bases = File('${out.path}/bases.tsv').openWrite();

  // First every definition, so that a use can name one of a file read later
  for (final path in files) {
    final result = contextOf(path).currentSession.getParsedUnit(path);
    if (result is ParsedUnitResult) result.unit.accept(Definitions(rel(path), result.lineInfo));
  }
  // Then every use
  final errors = <String, int>{};
  for (final path in files) {
    final result = await contextOf(path).currentSession.getResolvedUnit(path);
    if (result is! ResolvedUnitResult) continue;
    final repo = rel(path).split('/').first;
    errors[repo] = (errors[repo] ?? 0) + result.diagnostics.where((d) => d.severity == Severity.error).length;
    result.unit.accept(Uses(rel(path), result.lineInfo));
  }
  await defs.close();
  await refs.close();
  await bases.close();
  stderr.writeln('${files.length} files, ${packages.length} packages, errors by repository: $errors');
  stderr.writeln(counts);
}

// ---------- names ----------

/// The name of a type, as written
String? typeName(AstNode n) => switch (n) {
  ClassDeclaration() => n.namePart.typeName.lexeme,
  MixinDeclaration() => n.name.lexeme,
  EnumDeclaration() => n.namePart.typeName.lexeme,
  ExtensionDeclaration() => n.name?.lexeme,
  ExtensionTypeDeclaration() => n.namePart.typeName.lexeme,
  ClassTypeAlias() => n.name.lexeme,
  TypeAlias() => n.name.lexeme,
  _ => null,
};

/// The type around a member, or null for one written at the top of a file
AstNode? holder(AstNode member) {
  for (AstNode? n = member.parent; n != null; n = n.parent) {
    if (n is CompilationUnitMember) return n;
    if (n is CompilationUnit) return null;
  }
  return null;
}

/// The name of a member, with the name of its type: `Ship.sail`. Null inside an extension
/// without a name.
String? memberName(AstNode member, String name) {
  final h = holder(member);
  if (h == null) return name;
  final t = typeName(h);
  return t == null ? null : '$t.$name';
}

/// The name of a function, as defs.tsv writes it, or null when it is local or has no name
String? functionName(AstNode n) {
  if (n is MethodDeclaration) return memberName(n, n.name.lexeme);
  if (n is ConstructorDeclaration) {
    final name = n.name?.lexeme;
    return memberName(n, name == null || name == 'new' ? 'constructor' : name);
  }
  if (n is FunctionDeclaration && n.parent is CompilationUnit) return n.name.lexeme;
  return null;
}

/// The outermost function around a place, by the names that defs.tsv uses
String outermost(AstNode node) {
  var found = '';
  for (AstNode? n = node; n != null; n = n.parent) {
    final name = functionName(n);
    if (name != null) found = name;
  }
  return found;
}

/// What a name means: a definition of the corpus, "outside", "value", or empty when not known
String meaning(Element? e) {
  if (e == null) return '';
  e = e.baseElement;
  if (e is LocalVariableElement ||
      e is FormalParameterElement ||
      e is TypeParameterElement ||
      e is LocalFunctionElement ||
      e is PrefixElement ||
      e is LabelElement) {
    return 'value';
  }
  // A call of the unnamed constructor stands for its class.
  if (e is ConstructorElement && (e.name == null || e.name == '' || e.name == 'new')) e = e.enclosingElement;
  // What is not written in the code stands for what made it: the getter of a field for the field.
  e = e.nonSynthetic;
  final fragment = e.firstFragment;
  final source = fragment.libraryFragment?.source.fullName;
  if (source == null) return e.kind == ElementKind.DYNAMIC || e.kind == ElementKind.NEVER ? 'outside' : '';
  if (!source.startsWith('$corpus/')) return 'outside';
  final file = rel(source);
  final name = defsAt[file]?[fragment.nameOffset ?? fragment.offset];
  return name == null ? '' : '$file::$name';
}

// ---------- definitions ----------

class Definitions extends RecursiveAstVisitor<void> {
  final String file;
  final LineInfo lines;

  Definitions(this.file, this.lines);

  int line(int offset) => lines.getLocation(offset).lineNumber;

  void define(AstNode node, String? name, String kind, Token? at) {
    if (name == null || at == null) return;
    (defsAt[file] ??= {})[at.offset] = name;
    defs.writeln('$file\t$name\t$kind\t${line(at.offset)}\t${line(node.offset)}\t${line(node.end)}');
  }

  void type(AstNode node, Token? name) {
    final t = typeName(node);
    define(node, t, node is TypeAlias && node is! ClassTypeAlias ? 'type' : 'class', name);
  }

  @override
  void visitClassDeclaration(ClassDeclaration node) {
    type(node, node.namePart.typeName);
    super.visitClassDeclaration(node);
  }

  @override
  void visitMixinDeclaration(MixinDeclaration node) {
    type(node, node.name);
    super.visitMixinDeclaration(node);
  }

  @override
  void visitEnumDeclaration(EnumDeclaration node) {
    type(node, node.namePart.typeName);
    super.visitEnumDeclaration(node);
  }

  @override
  void visitExtensionDeclaration(ExtensionDeclaration node) {
    type(node, node.name);
    super.visitExtensionDeclaration(node);
  }

  @override
  void visitExtensionTypeDeclaration(ExtensionTypeDeclaration node) {
    type(node, node.namePart.typeName);
    // `extension type Meters(int value)`: the field that holds the value
    final part = node.namePart;
    final params = part is PrimaryConstructorDeclaration ? part.formalParameters.parameters : <FormalParameter>[];
    if (params.isNotEmpty) define(params.first, memberName(params.first, params.first.name?.lexeme ?? ''), 'field', params.first.name);
    super.visitExtensionTypeDeclaration(node);
  }

  @override
  void visitClassTypeAlias(ClassTypeAlias node) {
    type(node, node.name);
    super.visitClassTypeAlias(node);
  }

  @override
  void visitGenericTypeAlias(GenericTypeAlias node) {
    type(node, node.name);
    super.visitGenericTypeAlias(node);
  }

  @override
  void visitFunctionTypeAlias(FunctionTypeAlias node) {
    type(node, node.name);
    super.visitFunctionTypeAlias(node);
  }

  @override
  void visitMethodDeclaration(MethodDeclaration node) {
    // A getter or setter with code is a function; one without code only says that it is there.
    final kind = (node.isGetter || node.isSetter) && node.body is EmptyFunctionBody ? 'property' : 'function';
    define(node, functionName(node), kind, node.name);
    super.visitMethodDeclaration(node);
  }

  @override
  void visitConstructorDeclaration(ConstructorDeclaration node) {
    define(node, functionName(node), 'function', node.name ?? node.typeName?.token ?? node.factoryKeyword ?? node.beginToken);
    super.visitConstructorDeclaration(node);
  }

  @override
  void visitFunctionDeclaration(FunctionDeclaration node) {
    if (node.parent is CompilationUnit) define(node, node.name.lexeme, 'function', node.name);
    super.visitFunctionDeclaration(node);
  }

  @override
  void visitFieldDeclaration(FieldDeclaration node) {
    for (final v in node.fields.variables) {
      final name = memberName(node, v.name.lexeme);
      if (name == null) continue;
      (defsAt[file] ??= {})[v.name.offset] = name;
      defs.writeln('$file\t$name\tfield\t${line(v.name.offset)}\t${line(node.offset)}\t${line(node.end)}');
    }
    super.visitFieldDeclaration(node);
  }

  @override
  void visitTopLevelVariableDeclaration(TopLevelVariableDeclaration node) {
    for (final v in node.variables.variables) {
      (defsAt[file] ??= {})[v.name.offset] = v.name.lexeme;
      defs.writeln('$file\t${v.name.lexeme}\tvariable\t${line(v.name.offset)}\t${line(node.offset)}\t${line(node.end)}');
    }
    super.visitTopLevelVariableDeclaration(node);
  }

  @override
  void visitEnumConstantDeclaration(EnumConstantDeclaration node) {
    define(node, memberName(node, node.name.lexeme), 'member', node.name);
    super.visitEnumConstantDeclaration(node);
  }
}

// ---------- uses ----------

class Uses extends RecursiveAstVisitor<void> {
  final String file;
  final LineInfo lines;

  Uses(this.file, this.lines);

  void use(int offset, String name, String kind, Element? e, AstNode at) {
    final m = meaning(e);
    final key = '$kind ${m.contains('::') ? 'code' : m.isEmpty ? 'unknown' : m}';
    counts[key] = (counts[key] ?? 0) + 1;
    final where = lines.getLocation(offset);
    refs.writeln('$file\t${where.lineNumber}\t${where.columnNumber - 1}\t$name\t$kind\t${outermost(at)}\t$m');
  }

  void parent(AstNode child, NamedType? type) {
    if (type == null) return;
    final c = typeName(child);
    final m = meaning(type.element);
    if (c != null && m.contains('::')) bases.writeln('$file::$c\t$m');
  }

  void parents(AstNode node, {NamedType? extend, WithClause? mixins, ImplementsClause? interfaces, MixinOnClause? on}) {
    parent(node, extend);
    for (final t in mixins?.mixinTypes ?? <NamedType>[]) {
      parent(node, t);
    }
    for (final t in interfaces?.interfaces ?? <NamedType>[]) {
      parent(node, t);
    }
    for (final t in on?.superclassConstraints ?? <NamedType>[]) {
      parent(node, t);
    }
  }

  @override
  void visitClassDeclaration(ClassDeclaration node) {
    parents(node, extend: node.extendsClause?.superclass, mixins: node.withClause, interfaces: node.implementsClause);
    final e = node.declaredFragment?.element;
    final body = node.body;
    final written = body.members.any((m) => m is ConstructorDeclaration) || node.namePart is PrimaryConstructorDeclaration;
    if (e != null && !written && e.constructors.isNotEmpty) {
      final name = node.namePart.typeName;
      callsParent(e.constructors.first, name, node, '${name.lexeme}.constructor');
    }
    super.visitClassDeclaration(node);
  }

  @override
  void visitMixinDeclaration(MixinDeclaration node) {
    parents(node, interfaces: node.implementsClause, on: node.onClause);
    super.visitMixinDeclaration(node);
  }

  @override
  void visitEnumDeclaration(EnumDeclaration node) {
    parents(node, mixins: node.withClause, interfaces: node.implementsClause);
    super.visitEnumDeclaration(node);
  }

  @override
  void visitExtensionTypeDeclaration(ExtensionTypeDeclaration node) {
    parents(node, interfaces: node.implementsClause);
    super.visitExtensionTypeDeclaration(node);
  }

  @override
  void visitClassTypeAlias(ClassTypeAlias node) {
    parents(node, extend: node.superclass, mixins: node.withClause, interfaces: node.implementsClause);
    super.visitClassTypeAlias(node);
  }

  // Doc comments name code, but use none of it.
  @override
  void visitComment(Comment node) {}

  @override
  void visitImportDirective(ImportDirective node) {
    shown(node.combinators);
  }

  @override
  void visitExportDirective(ExportDirective node) {
    shown(node.combinators);
  }

  /// `show Ship`: an import of that name
  void shown(List<Combinator> combinators) {
    for (final c in combinators) {
      if (c is! ShowCombinator) continue;
      for (final n in c.shownNames) {
        use(n.offset, n.name, 'import', n.element, n);
      }
    }
  }

  @override
  void visitNamedType(NamedType node) {
    // `Ship(...)` calls the constructor: visitConstructorName writes it.
    final p = node.parent;
    final unnamedConstructor = p is ConstructorName && (p.name == null || p.name!.name == 'new');
    if (!unnamedConstructor && node.name.lexeme != 'void') use(node.name.offset, node.name.lexeme, 'type', node.element, node);
    super.visitNamedType(node);
  }

  @override
  void visitConstructorName(ConstructorName node) {
    final p = node.parent;
    final kind = p is ConstructorReference ? 'ref' : 'new';
    final name = node.name;
    if (name != null && name.name != 'new') {
      use(name.offset, name.name, kind, node.element, node);
    } else {
      use(node.type.name.offset, node.type.name.lexeme, kind, node.element, node);
    }
    super.visitConstructorName(node);
  }

  /// `this.decks` in the parameters of a constructor writes the field.
  @override
  void visitFieldFormalParameter(FieldFormalParameter node) {
    final e = node.declaredFragment?.element;
    if (e is FieldFormalParameterElement) use(node.name.offset, node.name.lexeme, 'ref', e.field, node);
    super.visitFieldFormalParameter(node);
  }

  /// A constructor that calls no other calls the unnamed constructor of the parent class. So does
  /// the constructor that a class with none gets: its uses are on the line of the class.
  void callsParent(ConstructorElement? e, Token at, AstNode node, [String? outer]) {
    final parent = e?.superConstructor;
    if (parent == null) return;
    final m = meaning(parent);
    final where = lines.getLocation(at.offset);
    final name = parent.enclosingElement.name ?? '';
    final key = 'call ${m.contains('::') ? 'code' : m.isEmpty ? 'unknown' : m} (implicit)';
    counts[key] = (counts[key] ?? 0) + 1;
    refs.writeln('$file\t${where.lineNumber}\t${where.columnNumber - 1}\t$name\tcall\t${outer ?? outermost(node)}\t$m');
  }

  @override
  void visitConstructorDeclaration(ConstructorDeclaration node) {
    final calls = node.initializers.any((i) => i is SuperConstructorInvocation || i is RedirectingConstructorInvocation);
    if (node.factoryKeyword == null && node.redirectedConstructor == null && !calls) {
      callsParent(node.declaredFragment?.element, node.name ?? node.typeName?.token ?? node.beginToken, node);
    }
    super.visitConstructorDeclaration(node);
  }

  @override
  void visitSuperConstructorInvocation(SuperConstructorInvocation node) {
    final e = node.element;
    final name = node.constructorName?.name ?? e?.enclosingElement.name ?? 'super';
    use(node.constructorName?.offset ?? node.superKeyword.offset, name, 'call', e, node);
    super.visitSuperConstructorInvocation(node);
  }

  @override
  void visitRedirectingConstructorInvocation(RedirectingConstructorInvocation node) {
    final e = node.element;
    final name = node.constructorName?.name ?? e?.enclosingElement.name ?? 'this';
    use(node.constructorName?.offset ?? node.thisKeyword.offset, name, 'call', e, node);
    super.visitRedirectingConstructorInvocation(node);
  }

  @override
  void visitEnumConstantDeclaration(EnumConstantDeclaration node) {
    // `gale(9)` calls the constructor that the enum declares.
    final e = node.constructorElement;
    if (e != null && !e.isOriginImplicitDefault) {
      final named = node.arguments?.constructorSelector?.name.name;
      final enumName = typeName(holder(node) ?? node) ?? '';
      use(node.name.offset, named ?? enumName, 'new', e, node);
    }
    super.visitEnumConstantDeclaration(node);
  }

  /// The element of a name that is written to, as `ship.speed = 3` or `count++`
  Element? written(SimpleIdentifier node) {
    AstNode target = node;
    final p = node.parent;
    if (p is PrefixedIdentifier && p.identifier == node) target = p;
    if (p is PropertyAccess && p.propertyName == node) target = p;
    final up = target.parent;
    if (up is AssignmentExpression && up.leftHandSide == target) return up.writeElement ?? up.readElement;
    if (up is PostfixExpression && up.operand == target) return up.writeElement ?? up.readElement;
    if (up is PrefixExpression && up.operand == target) return up.writeElement ?? up.readElement;
    return null;
  }

  @override
  void visitSimpleIdentifier(SimpleIdentifier node) {
    final p = node.parent;
    // Names that visit methods above write, and names that use nothing
    if (p is ConstructorName ||
        p is SuperConstructorInvocation ||
        p is RedirectingConstructorInvocation ||
        p is ConstructorSelector ||
        p is Label ||
        p is Combinator ||
        node.thisOrAncestorOfType<Directive>() != null) {
      return;
    }
    final e = node.element ?? written(node);
    if (e is PrefixElement) return;
    final String kind;
    if (p is MethodInvocation && p.methodName == node || p is DotShorthandInvocation && p.memberName == node) {
      kind = 'call';
    } else if (p is DotShorthandConstructorInvocation) {
      kind = 'new';
    } else if (e is InterfaceElement || e is TypeAliasElement || e is ExtensionElement || e is TypeParameterElement) {
      kind = 'type';
    } else {
      kind = 'ref';
    }
    use(node.offset, node.name, kind, e, node);
  }
}
