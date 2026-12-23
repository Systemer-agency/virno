// The server's closed lists are generated, not copied (only the enums, no typed
// client of the API). `tool/server_enums.dart` writes
// `lib/core/models/server_enums.g.dart` from the `rpc.discover` document
// (`docs/api/openrpc.json`): every named schema of `components.schemas` with
// `enum`, its codes in the server's order and its names (`x-enumLabels`,
// `x-groupLabels`).
//
// Rules, with zero tolerance in all of `lib/`:
// - the generated file holds the enums of the current document: a server that
//   adds, renames or drops a code fails this test until the file is
//   regenerated, and then the analyzer fails every switch that does not handle
//   the new code;
// - `no-enum-copies`: no hand-written enum read from or written to the wire
//   repeats a generated one. A copy of a generated enum (`LinkKind`,
//   `RegFilingKind`, `StepStatus`…) is not written again, not even with a spare
//   value: a copy is a list on the wire that shares at least two codes with one
//   generated enum and either has no code outside it but its fallback (the
//   value a parse falls back to with `??` or `orElse:`:
//   `ExplanationUnit.unknown`, the whole enum or a part of it) or holds every
//   code of it and one more besides the fallback (a `SectionItemKind` with
//   `HELP`);
// - `server-enum-switches`: a switch over a generated enum names every value,
//   with no `default:`, `case _:` or `_ =>` (the lint `no_default_cases` sees
//   only `default` of a switch statement), so a new state of the server is an
//   analyzer error, never a silent fallback.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/wire_enum.dart';

import '../../tool/server_enums/generate.dart';
import 'source_scanner.dart';

Map<String, Object?> _discover() =>
    jsonDecode(File(discoverPath).readAsStringSync()) as Map<String, Object?>;

/// A hand-written enum of `lib/`: its name, line, codes on the wire, the codes
/// a parse falls back to (`parseWire(values, w) ?? unknown`) and whether it is
/// sent to or read from the wire.
typedef DartEnum = ({
  String name,
  int line,
  Set<String> codes,
  Set<String> fallbacks,
  bool onWire,
});

/// The enums declared in [src] (a Dart library).
List<DartEnum> dartEnums(String src) {
  final code = blankComments(src);
  final blank = blankCommentsAndStrings(src);
  final out = <DartEnum>[];
  for (final m in RegExp(
    r'\benum\s+(\w+)(?:\s*<[^>{]*>)?(?:\s+(?:with|implements)\s+[^{]+)?\s*\{',
  ).allMatches(blank)) {
    final open = m.end - 1;
    final close = closingOf(blank, open);
    final body = blank.substring(open + 1, close);
    final values = body.split(';').first;
    final codes = <String>{};
    final codeOf = <String, String>{};
    var depth = 0;
    var start = 0;
    void value(int end) {
      final text = values.substring(start, end).trim();
      final name = RegExp(r'^(?:@\w+(?:\([^)]*\))?\s*)*(\w+)').firstMatch(text);
      if (name == null) return;
      // A value with the code as its first argument: `brick('BRICK')`.
      final paren = values.indexOf('(', start);
      final args = paren >= 0 && paren < end
          ? code.substring(open + 1 + paren + 1, open + 1 + end)
          : '';
      final wire = RegExp(r"""^\s*['"]([A-Z][A-Z0-9_]*)['"]""")
          .firstMatch(args);
      final c = wire?[1] ?? upperSnake(name[1]!);
      codes.add(c);
      codeOf[name[1]!] = c;
    }

    for (var i = 0; i < values.length; i++) {
      final c = values[i];
      if (c == '(' || c == '[' || c == '{') depth++;
      if (c == ')' || c == ']' || c == '}') depth--;
      if (c == ',' && depth == 0) {
        value(i);
        start = i + 1;
      }
    }
    value(values.length);
    final name = m[1]!;
    final rest = body.substring(values.length);
    // `?? Name.unknown` or `orElse: () => Name.unknown` anywhere in the
    // library, `?? unknown` or `orElse: () => unknown` in the body
    final fallbacks = {
      for (final f in [
        ...RegExp('\\?\\?\\s*$name\\.(\\w+)').allMatches(blank),
        ...RegExp('orElse:\\s*\\(\\)\\s*=>\\s*$name\\.(\\w+)')
            .allMatches(blank),
        ...RegExp(r'(?:\?\?|orElse:\s*\(\)\s*=>)\s*(\w+)').allMatches(rest),
      ])
        ?codeOf[f[1]!],
    };
    out.add((
      name: name,
      line: lineOf(blank, m.start),
      codes: codes,
      fallbacks: fallbacks,
      onWire:
          RegExp('\\bparseWire\\(\\s*(values|$name\\.values)\\b')
              .hasMatch(blank) ||
          RegExp(r'\b(wire|fromJson|toJson|parse)\b').hasMatch(rest),
    ));
  }
  return out;
}

/// Whether [e] repeats the generated enum of [codes]: at least two codes in
/// common, and either no other code besides the fallbacks of [e] (a copy, a
/// part of it, a copy with `unknown`) or all of [codes] and one more besides
/// the fallbacks (a copy with a spare value, with or without `unknown`). A list
/// of the client that only shares some words with the server is not a copy
/// (`REPORT`, `DOCUMENT`, `CATALOG`, `POLICY` compared with `MenuItemKind`).
bool isEnumCopy(DartEnum e, Set<String> codes) {
  if (e.codes.intersection(codes).length < 2) return false;
  final own = e.codes.difference(codes);
  final spare = own.difference(e.fallbacks);
  return spare.isEmpty || (spare.length <= 1 && e.codes.containsAll(codes));
}

/// `no-enum-copies` of [src] at [path] against the generated [server] enums
/// (Dart name → codes).
List<Violation> enumCopies(
  String path,
  String src,
  Map<String, Set<String>> server,
) => [
  for (final e in dartEnums(src))
    if (e.onWire)
      for (final MapEntry(key: name, value: codes) in server.entries)
        if (isEnumCopy(e, codes))
          Violation(
            path,
            e.line,
            'enum ${e.name} — копія переліку сервера $name: беріть '
            'згенерований (server_enums.g.dart)',
          ),
];

/// The case patterns of the arms of a switch [body] (its nested switches
/// blanked): the text before `=>` of each arm of a switch expression, or
/// between `case` and `:` of a switch statement, but not what an arm returns.
List<String> _patterns(String body) {
  final out = <String>[];
  for (final m in RegExp(r'\bcase\b([^:]*):').allMatches(body)) {
    out.add(m[1]!);
  }
  if (out.isNotEmpty) return out;
  var depth = 0;
  var start = 0;
  void arm(int end) {
    final text = body.substring(start, end);
    final arrow = text.indexOf('=>');
    if (arrow >= 0) out.add(text.substring(0, arrow));
  }

  for (var i = 0; i < body.length; i++) {
    final c = body[i];
    if (c == '(' || c == '[' || c == '{') depth++;
    if (c == ')' || c == ']' || c == '}') depth--;
    if (c == ',' && depth == 0) {
      arm(i);
      start = i + 1;
    }
  }
  arm(body.length);
  return out;
}

/// The `server-enum-switches` violations in [src] at [path]: a switch whose
/// cases name a value of one of the generated [enums] and that has a
/// `default:`, a `case _:` or a `_ =>`.
List<Violation> serverEnumSwitches(String path, String src, Set<String> enums) {
  final code = blankCommentsAndStrings(src);
  final named = RegExp('(?<![\\w.])(${enums.join('|')})\\.[a-z]\\w*');
  final out = <Violation>[];
  for (final m in RegExp(r'\bswitch\s*\(').allMatches(code)) {
    final head = closingOf(code, m.end - 1);
    final open = code.indexOf('{', head);
    if (open < 0) continue;
    final close = closingOf(code, open);
    // Only the arms of this switch: the bodies of nested switches are blanked.
    var body = code.substring(open + 1, close);
    for (final n in RegExp(
      r'\bswitch\s*\(',
    ).allMatches(body).toList().reversed) {
      final h = closingOf(body, n.end - 1);
      final o = body.indexOf('{', h);
      if (o < 0) continue;
      final c = closingOf(body, o);
      body = body.replaceRange(o + 1, c, ' ' * (c - o - 1));
    }
    if (!named.hasMatch(_patterns(body).join(' '))) continue;
    final wildcard = RegExp(
      r'(^|[{,;:])\s*(default\s*:|case\s+_\s*(:|when\b)|_\s*(=>|when\b))',
    );
    if (wildcard.hasMatch(body)) {
      out.add(
        Violation(
          path,
          lineOf(code, m.start),
          'switch над згенерованим переліком сервера з default / _: назвіть '
          'кожне значення — новий стан сервера має бути помилкою аналізатора',
        ),
      );
    }
  }
  return out;
}

void main() {
  final doc = _discover();
  final enums = serverEnums(doc);
  final server = {for (final e in enums) e.dart: e.codes.toSet()};

  test('server_enums.g.dart is the enums of docs/api/openrpc.json', () {
    expect(
      File(generatedPath).readAsStringSync(),
      generateServerEnums(doc),
      reason:
          'переліки сервера змінились: cd app && dart run '
          'tool/server_enums.dart (і обробіть нові значення у switch)',
    );
  });

  test('no-enum-copies: lib/ copies no closed list of the server', () {
    final found = [
      for (final (path, src) in libSources())
        if (!path.endsWith('.g.dart')) ...enumCopies(path, src, server),
    ];
    expect(found, isEmpty, reason: found.join('\n'));
  });

  test(
    'server-enum-switches: a switch over a server enum names every value',
    () {
      final names = server.keys.toSet();
      final found = [
        for (final (path, src) in libSources())
          if (!path.endsWith('.g.dart'))
            ...serverEnumSwitches(path, src, names),
      ];
      expect(found, isEmpty, reason: found.join('\n'));
    },
  );

  group('the generator', () {
    Map<String, Object?> docOf(Map<String, Object?> schemas) => {
      'components': <String, Object?>{'schemas': schemas},
    };
    const base = {
      'Element': {
        'type': 'string',
        'enum': ['A', 'B'],
      },
    };

    test('a named enum: its codes in order, its names; parts of the '
        'compaction and non-enums are not generated', () {
      final got = serverEnums(
        inline: const {},
        docOf({
          ...base,
          'Kind': {
            'type': 'string',
            'enum': ['NOT_FILED', 'IN', 'class9', '20'],
            'x-enumLabels': {'NOT_FILED': 'не подано', 'IN': 'у'},
            'x-groupLabels': {'NOT_FILED': 'Неподані'},
          },
          'enum:vatRate': {
            'type': 'string',
            'enum': ['X', 'Y'],
          },
          'field:kind': {
            'type': 'string',
            'enum': ['X', 'Y'],
          },
          'Amount': {'type': 'string'},
        }),
      );
      expect([for (final e in got) e.dart], ['CostElement', 'Kind']);
      final kind = got.last;
      expect(kind.codes, ['NOT_FILED', 'IN', 'class9', '20']);
      expect(kind.labels, {
        'label': {'NOT_FILED': 'не подано', 'IN': 'у'},
        'groupLabel': {'NOT_FILED': 'Неподані'},
      });
      final text = generateServerEnums(
        inline: const {},
        docOf({
          ...base,
          'Kind': {
            'type': 'string',
            'enum': ['NOT_FILED', 'IN'],
            'x-enumLabels': {'NOT_FILED': 'не подано'},
          },
        }),
      );
      expect(text, contains("  notFiled('NOT_FILED', 'не подано'),\n"));
      expect(text, contains("  in_('IN', null);\n"));
      expect(text, contains('  final String? label;\n'));
      expect(text, contains('enum Kind implements ServerEnum {'));
    });

    test('the Dart names of the codes', () {
      expect(valueName('NOT_FILED'), 'notFiled');
      expect(valueName('CLASS9'), 'class9');
      expect(valueName('singleTax1'), 'singleTax1');
      expect(valueName('DEFAULT'), 'default_');
      expect(valueName('IN'), 'in_');
      expect(valueName('VALUES'), 'values_');
      expect(valueName('20'), 'v20');
    });

    test('a renamed schema the document has no more fails', () {
      expect(() => serverEnums(docOf({})), throwsA(isA<FormatException>()));
    });

    test('a list of variants (`oneOf` of codes and `const`s) is an enum; '
        'a description of a variant is the doc of its value', () {
      final got = serverEnums(
        inline: const {},
        docOf({
          ...base,
          'Status': {
            'oneOf': [
              {
                'type': 'string',
                'enum': ['OPEN', 'CLOSED'],
              },
              {'type': 'string', 'const': 'BEFORE_START', 'description': 'До'},
            ],
          },
          'Mixed': {
            'oneOf': [
              {'const': 'A'},
              {'type': 'object'},
            ],
          },
        }),
      );
      expect([for (final e in got) e.dart], ['CostElement', 'Status']);
      expect(got.last.codes, ['OPEN', 'CLOSED', 'BEFORE_START']);
      expect(got.last.docs, {'BEFORE_START': 'До'});
    });

    group('an inline list named by the client', () {
      Map<String, Object?> doc() => {
        'methods': [
          {
            'name': 'x.export',
            'params': [
              {
                'name': 'format',
                'schema': {
                  'enum': ['ONE_C', 'CSV'],
                },
              },
              {
                'name': 'kinds',
                'schema': {
                  'type': 'array',
                  'items': {
                    'enum': ['A', 'B'],
                  },
                },
              },
            ],
            'result': {
              'schema': {
                'type': 'object',
                'properties': {
                  'mode': {
                    'anyOf': [
                      {r'$ref': '#/components/schemas/enum:mode-2'},
                      {'type': 'null'},
                    ],
                  },
                },
              },
            },
          },
        ],
        'components': {
          'schemas': {
            ...base,
            'enum:mode-2': {
              'enum': ['NONE', 'CHAIN', null],
              'x-enumLabels': {'NONE': 'ні', 'CHAIN': 'ланцюжком'},
            },
            'doc:x': {
              'properties': {
                'header': {
                  'properties': {
                    'mode': {
                      'allOf': [
                        {r'$ref': '#/components/schemas/enum:mode-2'},
                      ],
                    },
                    'state': {r'$ref': '#/components/schemas/Status'},
                  },
                },
                'tables': {
                  'properties': {
                    'rows': {
                      'type': 'array',
                      'items': {
                        'properties': {
                          'kind': {
                            'enum': ['ROUTE', 'HEATER'],
                          },
                        },
                      },
                    },
                  },
                },
              },
            },
            'Target': {
              'oneOf': [
                {
                  'properties': {
                    'kind': {'const': 'DASHBOARD', 'description': 'Стіл'},
                  },
                },
                {
                  'properties': {
                    'kind': {'const': 'SETTINGS'},
                    'tab': {
                      'enum': ['GENERAL', 'RATES'],
                    },
                  },
                },
              ],
            },
            'Status': {
              'enum': ['OPEN', 'CLOSED'],
            },
          },
        },
      };
      ServerEnumSchema one(String at, [List<String> also = const []]) =>
          serverEnums(
            doc(),
            inline: {'X': (what: 'x', at: at, also: also)},
          ).singleWhere((e) => e.dart == 'X');

      test('a parameter, its items, a result, a field, a row, a tag', () {
        expect(one('param x.export format').codes, ['ONE_C', 'CSV']);
        expect(one('param x.export kinds []').codes, ['A', 'B']);
        final mode = one('result x.export mode', ['doc:x header.mode']);
        expect(mode.codes, ['NONE', 'CHAIN']);
        expect(mode.labels, {
          'label': {'NONE': 'ні', 'CHAIN': 'ланцюжком'},
        });
        expect(one('doc:x tables.rows[].kind').codes, ['ROUTE', 'HEATER']);
        expect(one('Target kind').codes, ['DASHBOARD', 'SETTINGS']);
        expect(one('Target kind').docs, {'DASHBOARD': 'Стіл'});
        expect(one('Target tab').codes, ['GENERAL', 'RATES']);
        expect(
          generateServerEnums(
            doc(),
            inline: {
              'X': (what: 'Формат.', at: 'param x.export format', also: []),
            },
          ),
          contains('/// `rpc.discover`: `param x.export format` — an inline'),
        );
      });

      test('fails: no such place, a named schema now, the places parted', () {
        for (final at in [
          'param x.export encoding',
          'param y.export format',
          'result x.export kind',
          'doc:y header.mode',
          'doc:x header.nothing',
          'doc:x',
        ]) {
          expect(() => one(at), throwsA(isA<FormatException>()), reason: at);
        }
        expect(
          () => one('doc:x header.state'),
          throwsA(
            isA<FormatException>().having(
              (e) => e.message,
              'message',
              contains('named schema Status'),
            ),
          ),
        );
        expect(
          () => one('param x.export format', ['doc:x header.mode']),
          throwsA(isA<FormatException>()),
        );
      });
    });
  });

  group('the scanners', () {
    test('no-enum-copies: a copy on the wire, not a list of the client', () {
      const codes = {
        'RegformFilingKind': {'NOT_FILED', 'FILED'},
      };
      expect(
        enumCopies(
          'lib/x.dart',
          'enum RegFilingKind { notFiled, filed;\n'
              '  static RegFilingKind? of(String c) => parseWire(values, c);\n'
              '}',
          codes,
        ),
        hasLength(1),
      );
      expect(
        enumCopies(
          'lib/x.dart',
          "enum K { notFiled('NOT_FILED'), filed('FILED');\n"
              '  const K(this.wire);\n  final String wire;\n}',
          codes,
        ),
        hasLength(1),
      );
      // An enum with the same words that never goes on the wire is a list of
      // the client.
      expect(
        enumCopies('lib/x.dart', 'enum Place { notFiled, filed }', codes),
        isEmpty,
      );
      // More or fewer codes: another list.
      expect(
        enumCopies(
          'lib/x.dart',
          'enum K { notFiled, filed, overdue, late;\n'
              '  static K? parse(Object? w) => parseWire(values, w);\n}',
          codes,
        ),
        isEmpty,
      );
    });

    test('no-enum-copies: a copy with a spare value is a copy', () {
      const codes = {
        'TraceUnit': {'MONEY', 'RATE', 'DAYS', 'TEXT'},
        'MenuItemKind': {'DOCUMENT', 'CATALOG', 'REPORT', 'PROCESSOR'},
      };
      List<String> copies(String src) => [
        for (final v in enumCopies('lib/x.dart', src, codes)) v.message,
      ];
      // A part of the list and a fallback the parse degrades to (as a
      // hand-written `ExplanationUnit` would).
      expect(
        copies(
          'enum Unit { money, rate, days, unknown }\n'
          'final u = parseWire(Unit.values, w) ?? Unit.unknown;',
        ),
        [contains('TraceUnit')],
      );
      // The whole list and a fallback inside the enum (`ErpnStatus`).
      expect(
        copies(
          'enum Unit { money, rate, days, text, unknown;\n'
          '  static Unit parse(String w) => parseWire(values, w) ?? unknown;\n'
          '}',
        ),
        [contains('TraceUnit')],
      );
      // The whole list and one more value (`SectionItemKind` with `HELP`).
      expect(
        copies(
          'enum Kind { document, catalog, report, processor, help;\n'
          '  static Kind? parse(String w) => parseWire(values, w);\n}',
        ),
        [contains('MenuItemKind')],
      );
      // The fallback by `orElse`: a part of the list.
      expect(
        copies(
          "enum Unit { money('MONEY'), rate('RATE'), unknown('UNKNOWN');\n"
          '  const Unit(this.wire);\n  final String wire;\n'
          '  static Unit fromJson(Object? w) => values.firstWhere(\n'
          '      (v) => v.wire == w, orElse: () => Unit.unknown);\n}',
        ),
        [contains('TraceUnit')],
      );
      // The whole list, one more value and a fallback by `orElse`.
      expect(
        copies(
          'enum Kind { document, catalog, report, processor, help, unknown;\n'
          '  static Kind fromJson(Object? w) => values.firstWhere(\n'
          '      (v) => v.name.toUpperCase() == w, orElse: () => unknown);\n}',
        ),
        [contains('MenuItemKind')],
      );
      // An enum with a part of the list that never goes on the wire is a list
      // of the client.
      expect(copies('enum Unit { money, rate, unknown }'), isEmpty);
      // It shares words but has its own codes, so it is another list.
      expect(
        copies(
          'enum Drill { report, document, catalog, policy }\n'
          'final d = parseWire(Drill.values, w);',
        ),
        isEmpty,
      );
      // One code in common is not a copy.
      expect(
        copies(
          'enum Fmt { money, json, unknown }\n'
          'final f = parseWire(Fmt.values, w) ?? Fmt.unknown;',
        ),
        isEmpty,
      );
    });

    test('server-enum-switches: a wildcard over a server enum, not over '
        'another value', () {
      const names = {'DocStatus'};
      List<int> lines(String src) => [
        for (final v in serverEnumSwitches('lib/x.dart', src, names)) v.line,
      ];
      expect(lines('final t = switch (s) { DocStatus.posted => 1, _ => 0 };'), [
        1,
      ]);
      expect(
        lines(
          'switch (s) {\n  case DocStatus.posted:\n    a();\n  default:\n'
          '    b();\n}',
        ),
        [1],
      );
      expect(lines('switch (s) { case DocStatus.draft: case _: b(); }'), [1]);
      expect(
        lines(
          'final t = switch (s) {\n'
          '  DocStatus.posted => 1,\n  DocStatus.draft => 0,\n};',
        ),
        isEmpty,
      );
      // A wildcard of a nested switch over something else does not belong to
      // this switch.
      expect(
        lines(
          'final t = switch (s) {\n  DocStatus.posted => switch (n) '
          '{ 1 => a, _ => b },\n  DocStatus.draft => c,\n};',
        ),
        isEmpty,
      );
      expect(lines("final t = switch (c) { 'X' => 1, _ => 0 };"), isEmpty);
      // A switch over a string that returns a server enum is not a switch over
      // that enum.
      expect(
        lines(
          "final s = switch (q) {\n  'draft' => DocStatus.draft,\n"
          "  'posted' => DocStatus.posted,\n  _ => null,\n};",
        ),
        isEmpty,
      );
      // `_` inside a pattern of a record is not a wildcard arm
      expect(
        lines(
          'final t = switch ((s, n)) {\n  (DocStatus.posted, _) => 1,\n'
          '  (DocStatus.draft, _) => 0,\n};',
        ),
        isEmpty,
      );
    });
  });
}
