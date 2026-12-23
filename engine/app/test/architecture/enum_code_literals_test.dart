// `enum-code-literals`: a code of a closed list of the server is the generated
// enum (`server_enums.g.dart`), never a string. A string compared with a state
// that the server renamed is simply false, without a word from the analyzer
// (`'NEEDS_RECLOSE'`, `'FILED'`). A code is any value of an `enum` of the
// `rpc.discover` document written in UPPER_SNAKE_CASE (with an underscore, or
// of three letters or more); a violation is a string literal in `lib/` (outside
// the generated file) that is such a code.
//
// Zero everywhere in `lib/`, with no exceptions: a closed list that the server
// does not name yet calls for a request for its schema, not a string in the
// client.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import '../../tool/server_enums/generate.dart' show discoverPath;
import 'source_scanner.dart';

/// Every UPPER_SNAKE value of an `enum` of [doc].
Set<String> serverCodes(Object? doc) {
  final out = <String>{};
  final code = RegExp(r'^[A-Z][A-Z0-9]*(_[A-Z0-9]+)*$');
  void walk(Object? v) {
    if (v is Map<String, Object?>) {
      final e = v['enum'];
      if (e is List<Object?>) {
        for (final c in e) {
          // Two letters alone are words of other lists too (`'UA'` of a
          // locale): a code has an underscore or three letters.
          if (c is String &&
              code.hasMatch(c) &&
              (c.contains('_') || c.length > 2)) {
            out.add(c);
          }
        }
      }
      v.values.forEach(walk);
    } else if (v is List<Object?>) {
      v.forEach(walk);
    }
  }

  walk(doc);
  return out;
}

/// The string literals of [src] at [path] that are a code of [codes].
List<Violation> codeLiterals(String path, String src, Set<String> codes) => [
  for (final l in stringLiterals(src))
    if (codes.contains(l.value))
      Violation(
        path,
        lineOf(src, l.start),
        "'${l.value}' — код переліку сервера рядком: згенерований перелік",
      ),
];

void main() {
  final doc =
      jsonDecode(File(discoverPath).readAsStringSync()) as Map<String, Object?>;
  final codes = serverCodes(doc);

  test('enum-code-literals: a code of the server is its generated enum', () {
    final places = [
      for (final (path, src) in libSources())
        if (!path.endsWith('.g.dart')) ...codeLiterals(path, src, codes),
    ];
    expect(places, isEmpty, reason: places.join('\n'));
  });

  test('the scanner: a code as a string, not in a comment or a word', () {
    const codes = {'NEEDS_RECLOSE', 'FILED'};
    List<int> lines(String src) => [
      for (final v in codeLiterals('lib/x.dart', src, codes)) v.line,
    ];
    expect(lines("if (s == 'NEEDS_RECLOSE') {}"), [1]);
    expect(lines('x;\nswitch (s) { "FILED" => 1, _ => 0 }'), [2]);
    expect(lines("// 'FILED'\nfinal t = 'FILED_AT';"), isEmpty);
    expect(lines("final t = 'Подано FILED';"), isEmpty);
    expect(
      serverCodes({
        'a': {
          'enum': ['NOT_FILED', 'A', 'UA', 'singleTax1', null],
        },
        'b': [
          {
            'enum': ['OVERDUE', 'FIFO'],
          },
        ],
      }),
      {'NOT_FILED', 'OVERDUE', 'FIFO'},
    );
  });
}
