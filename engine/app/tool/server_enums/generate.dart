// The generator of the server's enums (only the enums, not a typed client of
// the API).
//
// Input: the OpenRPC document of `rpc.discover` (`ledgerd api-docs` writes the
// same document to `docs/api/openrpc.json`). Every closed list that the server
// declares as a named schema of `components.schemas` (`type: string` with
// `enum`) becomes a Dart enum in `lib/core/models/server_enums.g.dart`: its
// codes in the server's order, and its names where the server gives them
// (`x-enumLabels` → `label`, `x-groupLabels` → `groupLabel`, any
// `x-<kind>Labels` → `<kind>Label`). A `switch` over a generated enum is
// exhaustive in Dart 3, and the analyzer forbids `default` in it
// (`no_default_cases`), so a state the server adds is an analyzer error at
// every switch that does not handle it.
//
// The schemas with a prefix (`field:`, `enum:`, `param:`, `result:`, `type:`,
// `calcRule:`) are the shared parts that the compaction of the document names
// after their first use (`x-sharedSchemas`), not declarations of the server:
// their names change with the document, so they are not generated.
//
// The output is text that `dart format` leaves as it is: the test
// `test/architecture/server_enums_test.dart` compares the committed file with
// the result of this function for the current document, byte for byte.
library;

import 'dart:convert';

import 'inline.dart';

export 'inline.dart';

/// The path of the generated file, relative to `engine/app/`.
const generatedPath = 'lib/core/models/server_enums.g.dart';

/// The path of the `rpc.discover` document, relative to `engine/app/`.
const discoverPath = '../docs/api/openrpc.json';

/// Dart names for schemas whose own name a client library already uses for
/// something else. Each key must be a schema of the document: an entry the
/// document no longer has fails the generation (the server renamed its schema,
/// so remove the entry).
const renamed = <String, ({String dart, String why})>{
  'Element': (
    dart: 'CostElement',
    why:
        'mod-production `Element` (НП(С)БО 16, п. 21–26) is `Element` of '
        'package:flutter/widgets.dart; the server is asked to name it so',
  ),
};

/// Prefixes of the shared parts of the compaction (not declarations).
final _sharedPart = RegExp(r'^[A-Za-z]+:');

/// A generated enum: its Dart name, where the document declares it
/// ([schema]: a named schema, or the place of an inline list), the
/// description, the codes, the descriptions of single codes ([docs]) and the
/// names by kind (`label`, `groupLabel`, …: code → name).
typedef ServerEnumSchema = ({
  String dart,
  String schema,
  String? description,
  List<String> codes,
  Map<String, String> docs,
  Map<String, Map<String, String>> labels,
});

/// The codes of [schema] if it is a closed list of strings, with the
/// descriptions of the codes that a separate variant describes; `null` if it is
/// not a closed list. A closed list is an `enum` of strings, or a `oneOf` /
/// `anyOf` whose every branch is one (schemars writes a variant with a doc
/// comment as a `const` branch). `null` among the values and a `type: null`
/// branch stand for an optional field, not a code; a `$ref` branch (a named
/// list inside a list) does not make a separate list.
({List<String> codes, Map<String, String> docs})? closedList(
  Map<String, Object?> schema,
) {
  final values = schema['enum'];
  if (values is List<Object?>) {
    final codes = [
      for (final v in values)
        if (v is String) v,
    ];
    if (codes.isEmpty || codes.length != values.whereType<Object>().length) {
      return null;
    }
    return (codes: codes, docs: const {});
  }
  if (schema['const'] case final String c) {
    final d = schema['description'];
    return (codes: [c], docs: {if (d is String) c: d});
  }
  final branches = schema['oneOf'] ?? schema['anyOf'];
  if (branches is! List<Object?> || branches.isEmpty) return null;
  final codes = <String>[];
  final docs = <String, String>{};
  for (final b in branches) {
    if (b is! Map<String, Object?>) return null;
    if (b['type'] == 'null' && b.length == 1) continue;
    if (b.containsKey(r'$ref')) return null;
    final part = closedList(b);
    if (part == null) return null;
    codes.addAll(part.codes);
    docs.addAll(part.docs);
  }
  if (codes.isEmpty || codes.toSet().length != codes.length) return null;
  return (codes: codes, docs: docs);
}

/// The named enums of [doc] (an OpenRPC document; none when [named] is `false`,
/// only the schemas of [only] when given) and the inline lists of [inline]
/// (default: [inlineEnums]), sorted by Dart name. A client of a module of
/// another edition generates its own lists from the document of its build:
/// either its inline lists without the named enums, which the program's file
/// has, or the named enums that only its build has ([only]).
List<ServerEnumSchema> serverEnums(
  Map<String, Object?> doc, {
  Map<String, InlineEnum> inline = inlineEnums,
  bool named = true,
  Set<String>? only,
}) {
  final components = doc['components'];
  final schemas = components is Map<String, Object?>
      ? components['schemas']
      : null;
  if (schemas is! Map<String, Object?>) {
    throw const FormatException('no components.schemas in the document');
  }
  for (final name in named && only == null ? renamed.keys : const <String>[]) {
    if (!schemas.containsKey(name)) {
      throw FormatException(
        'renamed: the document has no schema «$name» any more — remove its '
        'entry from tool/server_enums/generate.dart',
      );
    }
  }
  final out = <ServerEnumSchema>[];
  for (final MapEntry(key: name, value: schema) in schemas.entries) {
    if (!named ||
        (only != null && !only.contains(name)) ||
        _sharedPart.hasMatch(name) ||
        schema is! Map<String, Object?>) {
      continue;
    }
    final list = closedList(schema);
    if (list == null) continue;
    final codes = list.codes;
    final labels = labelsOf(schema, codes);
    final description = schema['description'];
    out.add((
      dart: renamed[name]?.dart ?? name,
      schema: name,
      description: description is String ? description : null,
      codes: codes,
      docs: list.docs,
      labels: labels,
    ));
  }
  final generated = {for (final e in out) e.schema};
  for (final MapEntry(key: dart, value: decl) in inline.entries) {
    final at = resolveInline(doc, decl.at, dart, generated);
    for (final also in decl.also) {
      final other = resolveInline(doc, also, dart, generated);
      if (other.codes.toSet().length != at.codes.toSet().length ||
          !other.codes.toSet().containsAll(at.codes)) {
        throw FormatException(
          'inline enum «$dart»: «$also» declares ${other.codes}, «${decl.at}» '
          '${at.codes} — the lists parted: name them apart',
        );
      }
    }
    out.add((
      dart: dart,
      schema: decl.at,
      description: decl.what,
      codes: at.codes,
      docs: at.docs,
      labels: at.labels,
    ));
  }
  out.sort((a, b) => a.dart.compareTo(b.dart));
  final names = <String>{};
  for (final e in out) {
    if (!names.add(e.dart)) {
      throw FormatException('two schemas give the Dart enum «${e.dart}»');
    }
  }
  return out;
}

/// The names of [codes] by kind in [schema]: `x-enumLabels` → `label`,
/// `x-<kind>Labels` → `<kind>Label`.
Map<String, Map<String, String>> labelsOf(
  Map<String, Object?> schema,
  List<String> codes,
) {
  final labels = <String, Map<String, String>>{};
  for (final MapEntry(:key, :value) in schema.entries) {
    final m = RegExp(r'^x-([a-z][A-Za-z]*)Labels$').firstMatch(key);
    if (m == null || value is! Map<String, Object?>) continue;
    final kind = m[1] == 'enum' ? 'label' : '${m[1]}Label';
    labels[kind] = {
      for (final MapEntry(:key, :value) in value.entries)
        if (value is String && codes.contains(key)) key: value,
    };
  }
  return labels;
}

/// The closed list at the place [at] of [doc] (grammar: [InlineEnum]) for the
/// inline enum [dart]. Fails when the document has no such place (the server
/// moved or renamed it) and when the list there is a named schema of [named]
/// (the server names it now, so it is generated by itself).
({
  List<String> codes,
  Map<String, String> docs,
  Map<String, Map<String, String>> labels,
})
resolveInline(
  Map<String, Object?> doc,
  String at,
  String dart,
  Set<String> named,
) {
  Never fail(String why) => throw FormatException(
    'inline enum «$dart» (tool/server_enums/inline.dart): $why — fix the entry',
  );
  final schemas =
      (doc['components'] as Map<String, Object?>)['schemas']
          as Map<String, Object?>;
  final words = at.split(' ');
  Object? node;
  List<String> path;
  switch (words) {
    case ['param', final method, final name, ...final rest]:
      final params = _method(doc, method)?['params'];
      final p = params is List<Object?>
          ? params.whereType<Map<String, Object?>>().where(
              (p) => p['name'] == name,
            )
          : const <Map<String, Object?>>[];
      if (p.isEmpty) fail('method $method has no parameter $name');
      node = p.single['schema'];
      path = rest.isEmpty ? const [] : rest.single.split('.');
    case ['result', final method, ...final rest]:
      final result = _method(doc, method)?['result'];
      if (result is! Map<String, Object?>) fail('no method $method');
      node = result['schema'];
      path = rest.isEmpty ? const [] : rest.single.split('.');
    case [final schema, final rest]:
      if (!schemas.containsKey(schema)) fail('no schema $schema');
      node = schemas[schema];
      path = rest.split('.');
    default:
      fail('«$at» is no place');
  }
  Map<String, Object?> deref(Object? n) {
    var s = n;
    for (var i = 0; i < 16; i++) {
      if (s is! Map<String, Object?>) fail('«$at» is no schema');
      final r = s[r'$ref'];
      if (r is! String) return s;
      final name = r.substring(r.lastIndexOf('/') + 1);
      if (named.contains(name)) {
        fail('«$at» is the named schema $name now: use the generated $name');
      }
      s = schemas[name];
    }
    fail('«$at»: a loop of \$ref');
  }

  // The schema of property [name] of [s]: its own, or that of the one branch of
  // a union (`oneOf`, `anyOf`, `allOf`) that has it.
  Object? property(Map<String, Object?> s, String name) {
    final own = s['properties'];
    if (own is Map<String, Object?> && own.containsKey(name)) return own[name];
    final found = <Object?>[];
    for (final key in const ['oneOf', 'anyOf', 'allOf']) {
      final branches = s[key];
      if (branches is! List<Object?>) continue;
      for (final b in branches) {
        if (b is Map<String, Object?> && b['type'] == 'null') continue;
        final p = property(deref(b), name);
        if (p != null) found.add(p);
      }
    }
    if (found.length == 1) return found.single;
    // A tag that every branch has (`kind` of a union of objects): the list of
    // all branches.
    if (found.length > 1 && found.every((f) => f is Map<String, Object?>)) {
      return {'oneOf': found};
    }
    return null;
  }

  // A nullable value is `anyOf: [<schema>, {type: null}]`, a described one
  // `allOf: [<schema>]`: the schema.
  Map<String, Object?> unwrap(Map<String, Object?> s) {
    final all = s['allOf'];
    if (all is List<Object?> && all.length == 1) {
      return unwrap(deref(all.single));
    }
    final any = s['anyOf'];
    if (any is List<Object?> && any.length == 2) {
      final rest = any.where(
        (b) => !(b is Map<String, Object?> && b['type'] == 'null'),
      );
      if (rest.length == 1 && (rest.single as Map).containsKey(r'$ref')) {
        return deref(rest.single);
      }
    }
    return s;
  }

  var s = unwrap(deref(node));
  for (final word in path) {
    if (word == '[]') {
      if (s['items'] == null) fail('«$at» is no list');
      s = unwrap(deref(s['items']));
      continue;
    }
    final list = word.endsWith('[]');
    final name = list ? word.substring(0, word.length - 2) : word;
    final p = property(s, name);
    if (p == null) fail('«$at»: no property $name');
    s = unwrap(deref(p));
    if (list) {
      if (s['items'] == null) fail('«$at»: $name is no list');
      s = unwrap(deref(s['items']));
    }
  }
  final out = closedList(s);
  if (out == null) fail('«$at» is no closed list');
  return (codes: out.codes, docs: out.docs, labels: labelsOf(s, out.codes));
}

Map<String, Object?>? _method(Map<String, Object?> doc, String name) {
  final methods = doc['methods'];
  if (methods is! List<Object?>) return null;
  return methods
      .whereType<Map<String, Object?>>()
      .where((m) => m['name'] == name)
      .firstOrNull;
}

/// Names an enum value cannot take: Dart reserved words, and the members of
/// every enum and of the generated ones.
const _taken = {
  'assert', 'break', 'case', 'catch', 'class', 'const', 'continue', //
  'default', 'do', 'else', 'enum', 'extends', 'false', 'final', 'finally',
  'for', 'if', 'in', 'is', 'new', 'null', 'rethrow', 'return', 'super',
  'switch', 'this', 'throw', 'true', 'try', 'var', 'void', 'while', 'with',
  'values', 'index', 'name', 'hashCode', 'runtimeType', 'toString',
  'noSuchMethod', 'wire', 'parse', 'label',
  // Core library types that a value would shadow inside the enum.
  'int', 'bool', 'double', 'num', 'String', 'Object', 'dynamic', 'Never',
};

/// The Dart name of the value [code]: `NOT_FILED` → `notFiled`, `CLASS9` →
/// `class9`; a camelCase code stays as it is (`singleTax1`), a word that Dart
/// or the enum takes gets `_` (`DEFAULT` → `default_`), and a code that starts
/// with a digit gets `v` (`20` → `v20`).
String valueName(String code) {
  String name;
  if (RegExp(r'^[A-Z0-9_]+$').hasMatch(code)) {
    final words = code.toLowerCase().split('_').where((w) => w.isNotEmpty);
    name = [
      for (final (i, w) in words.indexed)
        i == 0 ? w : '${w[0].toUpperCase()}${w.substring(1)}',
    ].join();
  } else {
    name = code.replaceAll(RegExp(r'[^A-Za-z0-9_]'), '_');
    if (name.isNotEmpty) name = '${name[0].toLowerCase()}${name.substring(1)}';
  }
  if (name.isEmpty || RegExp(r'^[0-9]').hasMatch(name)) name = 'v$name';
  if (_taken.contains(name) || name.endsWith('Label')) name = '${name}_';
  return name;
}

const _width = 80;

/// A Dart string literal of [s] in single quotes.
String _quote(String s) =>
    "'${s.replaceAll(r'\', r'\\').replaceAll("'", r"\'").replaceAll(r'$', r'\$').replaceAll('\n', r'\n')}'";

/// [head]`(`[args]`)`[tail] at [indent]: on one line if it fits, otherwise one
/// argument per line with a trailing comma, as `dart format` writes it.
String _call(String indent, String head, List<String> args, String tail) {
  final line = '$indent$head(${args.join(', ')})$tail';
  if (line.length <= _width) return '$line\n';
  final inner = '$indent  ';
  return '$indent$head(\n${args.map((a) => '$inner$a,\n').join()}$indent)$tail\n';
}

/// A doc comment of [text] wrapped at the width, at [indent].
String _doc(String indent, String text) {
  final out = StringBuffer();
  // A line break in the server's comment becomes a space; a blank line starts a
  // new paragraph.
  final paragraphs = text
      .split(RegExp(r'\n\s*\n'))
      .map((p) => p.replaceAll(RegExp(r'\s*\n\s*'), ' ').trim());
  for (final (i, paragraph) in paragraphs.indexed) {
    if (i > 0) out.writeln('$indent///');
    var line = '$indent///';
    for (final word in paragraph.split(' ').where((w) => w.isNotEmpty)) {
      if (line.length + 1 + word.length > _width && line != '$indent///') {
        out.writeln(line);
        line = '$indent///';
      }
      line += ' $word';
    }
    out.writeln(line);
  }
  return out.toString();
}

/// The text of `server_enums.g.dart` for [doc]. A client of a module of another
/// edition writes its own file of its [inline] lists ([named] `false`) or of
/// the named enums that [only] its build has. [source] is the document it is
/// generated from, [command] is how to write it again, and [wireImport] is the
/// import of `ServerEnum`.
String generateServerEnums(
  Map<String, Object?> doc, {
  Map<String, InlineEnum> inline = inlineEnums,
  bool named = true,
  Set<String>? only,
  String tool = 'tool/server_enums.dart',
  String source = 'docs/api/openrpc.json',
  String command = 'cd app && dart run tool/server_enums.dart',
  String wireImport = '../wire_enum.dart',
}) {
  final enums = serverEnums(doc, inline: inline, named: named, only: only);
  final out = StringBuffer()
    ..writeln('// GENERATED by $tool from rpc.discover ($source).')
    ..writeln('// Do not edit: $command')
    ..writeln('//')
    ..writeln(
      '// The closed lists of the server (named schemas of '
      'components.schemas).',
    )
    ..writeln(
      '// A switch over them is exhaustive and has no default '
      '(no_default_cases): a',
    )
    ..writeln(
      '// value the server adds is an error of the analyzer at every '
      'switch.',
    )
    ..writeln('library;')
    ..writeln()
    ..writeln("import '$wireImport';");
  for (final e in enums) {
    out.writeln();
    if (e.description case final d?) {
      out
        ..write(_doc('', d))
        ..writeln('///');
    }
    out
      ..write(
        _doc(
          '',
          e.schema.contains(' ')
              ? '`rpc.discover`: `${e.schema}` — an inline list the client '
                    'names until the server does.'
              : '`rpc.discover`: `components.schemas.${e.schema}`.',
        ),
      )
      ..writeln('enum ${e.dart} implements ServerEnum {');
    final kinds = e.labels.keys.toList()..sort(_labelOrder);
    // A name kind that every code has is required; otherwise it is nullable.
    bool whole(String kind) => e.labels[kind]!.length == e.codes.length;
    for (final (i, code) in e.codes.indexed) {
      final args = [
        _quote(code),
        for (final k in kinds)
          if (e.labels[k]![code] case final l?) _quote(l) else 'null',
      ];
      final last = i == e.codes.length - 1;
      final name = valueName(code);
      if (e.docs[code] case final d?) {
        if (i > 0) out.writeln();
        out.write(_doc('  ', d));
      }
      if (args.length == 1) {
        out.writeln('  $name(${args.single})${last ? ';' : ','}');
      } else {
        out.write(_call('  ', name, args, last ? ';' : ','));
      }
    }
    out
      ..writeln()
      ..write(
        _call('  ', 'const ${e.dart}', [
          'this.wire',
          for (final k in kinds) 'this.$k',
        ], ';'),
      )
      ..writeln()
      ..writeln('  @override')
      ..writeln('  final String wire;');
    for (final k in kinds) {
      out
        ..writeln()
        ..writeln(
          '  /// `x-${k == 'label' ? 'enum' : k.substring(0, k.length - 5)}'
          'Labels` of the schema.',
        )
        ..writeln('  final String${whole(k) ? '' : '?'} $k;');
    }
    final parse =
        '  static ${e.dart}? parse(Object? wire) => parseWire(values, wire);';
    out
      ..writeln()
      ..writeln(
        '  /// The value of the code [wire], else `null` (a code of a newer '
        'server).',
      )
      ..writeln(
        parse.length <= _width
            ? parse
            : '  static ${e.dart}? parse(Object? wire) =>\n'
                  '      parseWire(values, wire);',
      )
      ..writeln('}');
  }
  return out.toString();
}

int _labelOrder(String a, String b) => a == 'label'
    ? (b == 'label' ? 0 : -1)
    : b == 'label'
    ? 1
    : a.compareTo(b);

/// [generateServerEnums] of the JSON text [json].
String generateServerEnumsFromJson(String json) =>
    generateServerEnums(jsonDecode(json) as Map<String, Object?>);
