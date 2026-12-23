// `no-client-accounting`: the client computes no amount. A total, a balance, a
// difference, VAT or a share comes from the server (a field of the result,
// `setup.preview`, `doc.recalculate`): a Dart copy of the server's arithmetic
// sooner or later computes something else, as with the «Підсумок» of the
// wizard, the control of 00, a typed 0 that is not sent, or «Доступно до
// відшкодування» of the VAT return. The features only show what they are told;
// how a number is written (thousands, a rate as percent) is the job of
// `lib/core/format/`. The generic widgets are no exception: the totals of a
// matrix (`MatrixGrid`: the timesheet, the roster of shifts) are the server's
// `matrixInfo`.
//
// Not one violation is allowed anywhere in `lib/` outside `lib/core/format/`,
// with no exceptions:
//
// 1. `Decimal`: the compiler enforces it, and this rule keeps its doors shut.
//    The class (`lib/core/format/src/decimal.dart`) has no binary `+ - *` and
//    no public minor units: those are the extensions `DecimalArithmetic` and
//    `DecimalUnits`, which the client's door (`lib/core/format/decimal.dart`)
//    hides and only `lib/core/format/decimal_arithmetic.dart` exports. So
//    `a.amount + b.paid` over `Decimal` fields of models is an analyzer error,
//    whichever file declares them. The doors:
//    - no import or export of the arithmetic or of `core/format/src/`: a
//      directive's URI is all its string literals joined (raw, triple-quoted,
//      adjacent; a conditional URI too), and its path is normalized (`.`, `..`)
//      alike for `package:` and a relative URI; only the two doors export, each
//      as it is;
//    - no `part` / `part of` across the edge of `lib/core/format/` (a part
//      belongs to the same library);
//    - no custom arithmetic around the class: no `extension` (or extension
//      type) that names `Decimal`, no `typedef` of it, no extension that
//      declares an arithmetic operator on any type (`on Object` would lend `+`
//      to `Decimal`), no `BigInt` (minor units under another name);
//    - the class body declares no binary operator and no public `BigInt`.
//    The tests (`test/`, `integration_api/`: server fakes, expected sums over
//    live answers, tests of the formatting) may import the arithmetic.
// 2. Numbers parsed out of a value: a scanner checks them (Dart cannot take `+`
//    away from `double`, `num`, `int`, and any value can be written out and
//    parsed again). It reports an operator `+ - * /` (`+=`, `-=`) with an
//    operand that is `double` / `num` / `int` / `BigInt` `.…parse(…)`, or a
//    name the file assigns from a `double` / `num` one (also in brackets), or a
//    getter or a function that returns one (`=> double.parse(…)`). A name from
//    `int.parse` is a count, a month or an index (`month - 1`) and is not
//    followed. A `double` of the layout (a width, an offset) is no amount.
//    Comparisons (`>`, `==`, `isZero`, `isNegative`) are not arithmetic:
//    showing a sign or hiding a zero is up to the screen.
//
// The trusted zone is `lib/core/format/` itself: code review must catch a
// change there that opens the doors (a public `plus(a, b)`).
//
// A figure that the screen needs and the server does not give has to be
// requested from the server.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// [src] with comments and the text of strings blanked, the interpolations
/// (`${…}`, `$name`) kept: the arithmetic of a message is arithmetic too.
String codeOf(String src) {
  final out = blankComments(src).split('');
  for (final l in stringLiterals(src)) {
    final v = l.value;
    var i = 0;
    while (i < v.length) {
      if (v.startsWith(r'${', i)) {
        var depth = 0;
        var j = i + 1;
        for (; j < v.length; j++) {
          if (v[j] == '{') depth++;
          if (v[j] == '}' && --depth == 0) break;
        }
        i = j + 1;
        continue;
      }
      if (v[i] == r'$' &&
          i + 1 < v.length &&
          RegExp(r'[A-Za-z_]').hasMatch(v[i + 1])) {
        i++;
        while (i < v.length && RegExp(r'\w').hasMatch(v[i])) {
          i++;
        }
        continue;
      }
      if (v[i] != '\n') out[l.start + i] = ' ';
      i++;
    }
  }
  return out.join();
}

/// A number parsed out of a value, up to its opening bracket: an operand
/// right in the expression.
const _parse = r'(?:double|num|int|BigInt)\.(?:try)?[pP]arse\(';

/// Matches a fractional number parsed out of a value, which a name bound to it
/// then carries. A name from `int.parse` is a count, a month or the index of a
/// row (`month - 1`, `i + 1`), not an amount; `int.parse(…)` itself next to an
/// operator still counts.
const _fractionParse = r'(?:double|num)\.(?:try)?[pP]arse\(';

/// The names that [code] binds to a fractional number parsed out of a value: a
/// variable assigned from one (also in brackets), or a getter or a function
/// returning one. A `double` of the layout (a width, an offset) is no amount:
/// only a number parsed out of a value counts.
Set<String> numericNames(String code) => {
  for (final re in [
    // `final x = double.parse(…)`, `x = (double.parse(…))`
    RegExp('([A-Za-z_]\\w*)\\s*=\\s*(?:\\(\\s*)*$_fractionParse'),
    // `double get v => double.parse(…)`
    RegExp('\\bget\\s+([A-Za-z_]\\w*)\\s*=>\\s*(?:\\(\\s*)*$_fractionParse'),
    // `double v(String s) => double.parse(s)`
    RegExp(
      '([A-Za-z_]\\w*)\\s*\\([^()]*\\)\\s*=>\\s*(?:\\(\\s*)*$_fractionParse',
    ),
  ])
    for (final m in re.allMatches(code)) m[1]!,
}..removeAll(const {'Function', 'get', 'set'});

/// The arithmetic over parsed numbers of [src] at [path].
List<Violation> clientAccounting(String path, String src) {
  if (!path.startsWith('lib/') || path.startsWith('lib/core/format/')) {
    return const [];
  }
  final code = codeOf(src);
  final names = numericNames(code);
  final operand = [
    // A number parsed out of a value right in the expression:
    // `s + double.parse(a)`, `int.parse(a) + int.parse(b)`.
    '$_parse[^;]*?\\)',
    if (names.isNotEmpty) '(?:${names.map(RegExp.escape).join('|')})\\b',
  ].join('|');
  final out = <int>{};
  void at(int offset) => out.add(lineOf(code, offset));
  // An operand right after a binary operator: the operator follows a value (a
  // name, `)`, `]`, `!`), so a unary minus or a sign is not counted.
  for (final m in RegExp(
    '[\\w)\\]!]\\s*([-+*/]=?)\\s*(?:\\(\\s*)*(?:$operand)',
  ).allMatches(code)) {
    at(m.start + m[0]!.indexOf(m[1]!));
  }
  // An operand right before a binary operator.
  for (final m in RegExp(
    '(?<![\\w.])(?:$operand)(?:\\([^;]*?\\))?[!]?\\s*(?:[-+*/]=?)(?![-+/=*>])\\s*[\\w(]',
  ).allMatches(code)) {
    at(m.start);
  }
  return [
    for (final line in out.toList()..sort())
      Violation(
        path,
        line,
        'арифметика над сумами в клієнті: число дає сервер, клієнт показує',
      ),
  ];
}

/// The door of the decimal arithmetic, the door of the client, and the
/// library behind both.
const arithmeticDoor = 'lib/core/format/decimal_arithmetic.dart';
const clientDoor = 'lib/core/format/decimal.dart';
const decimalSrc = 'lib/core/format/src/';
const formatDir = 'lib/core/format/';

/// A library directive (`import`, `export`, `part`, `part of`): the URIs it
/// names, each with its adjacent string literals joined (a conditional import
/// names several), and whatever follows the last URI up to `;`.
typedef Directive = ({
  String keyword,
  List<String> uris,
  String tail,
  int line,
});

/// The directives of [src].
List<Directive> directivesOf(String src) {
  final blank = blankCommentsAndStrings(src);
  final literals = stringLiterals(src).toList();
  final out = <Directive>[];
  for (final m in RegExp(
    r'''(?<![\w$.])(?:(import|export)\s*(?=r?['"])|(part)\s*(?=r?['"])|(part\s+of)\s*(?=r?['"]|[A-Za-z_]))''',
  ).allMatches(blank)) {
    final keyword = (m[1] ?? m[2] ?? m[3]!).replaceAll(RegExp(r'\s+'), ' ');
    final semi = blank.indexOf(';', m.end);
    final end = semi < 0 ? blank.length : semi;
    final own = [
      for (final l in literals)
        if (l.start >= m.end && l.start < end) l,
    ];
    final uris = <String>[];
    var after = m.end;
    for (var i = 0; i < own.length; i++) {
      final l = own[i];
      final gap = blank.substring(after, l.start);
      // Adjacent literals have only quotes, `r` and blanks between them.
      final glued = i > 0 && gap.replaceAll(RegExp(r'''[\s'"r]'''), '').isEmpty;
      if (glued) {
        uris[uris.length - 1] += l.value;
      } else {
        uris.add(l.value);
      }
      after = l.start + l.value.length;
    }
    final tail = blank
        .substring(after, end)
        .replaceFirst(RegExp(r'''^['"]+'''), '')
        .replaceAll(RegExp(r'\s+'), ' ')
        .trim();
    out.add((
      keyword: keyword,
      uris: uris,
      tail: tail,
      line: lineOf(blank, m.start),
    ));
  }
  return out;
}

/// The path under `engine/app/` that a URI in [from] names, with `.` and `..`
/// resolved and percent escapes decoded, alike for `package:oblik/…` (from
/// `lib/`) and a relative URI. Another scheme (`file:`) gives its path; another
/// package or a `dart:` library gives `null`.
String? targetOf(String from, String uri) {
  final u = uri.trim();
  final List<String> segments;
  if (u.startsWith('dart:')) return null;
  if (u.startsWith('package:')) {
    final rest = u.substring('package:'.length);
    final slash = rest.indexOf('/');
    if (slash < 0 || rest.substring(0, slash) != 'oblik') return null;
    segments = ['lib', ...rest.substring(slash + 1).split('/')];
  } else if (RegExp(r'^[A-Za-z][\w+.-]*:').hasMatch(u)) {
    segments = (Uri.tryParse(u)?.path ?? u).split('/');
  } else {
    segments = [...from.split('/')..removeLast(), ...u.split('/')];
  }
  final out = <String>[];
  for (final raw in segments) {
    String seg;
    try {
      seg = Uri.decodeComponent(raw);
    } on ArgumentError {
      seg = raw;
    }
    if (seg.isEmpty || seg == '.') continue;
    if (seg == '..') {
      if (out.isNotEmpty) out.removeLast();
      continue;
    }
    out.add(seg);
  }
  return out.join('/');
}

bool _isArithmeticDoor(String t) =>
    t.endsWith('core/format/decimal_arithmetic.dart');
bool _isBehindDoors(String t) => t.contains('core/format/src/');
bool _inFormat(String t) =>
    t.startsWith(formatDir) || t.contains('/$formatDir');

/// The directives of [src] at [path] that open up the arithmetic of decimals:
/// an import from outside `lib/core/format/`, an export other than the two
/// doors as they are (an export from `lib/core/format/` would open it to every
/// importer of the exporting file), or a `part` / `part of` across the edge of
/// `lib/core/format/`.
List<Violation> arithmeticDoors(String path, String src) {
  if (!path.startsWith('lib/')) return const [];
  final out = <Violation>[];
  void add(int line, String message) => out.add(Violation(path, line, message));
  for (final d in directivesOf(src)) {
    if (d.keyword == 'part of' && d.uris.isEmpty) {
      add(d.line, 'part of за назвою бібліотеки: лише URI (межа core/format/)');
      continue;
    }
    for (final uri in d.uris) {
      final target = targetOf(path, uri);
      if (target == null) continue;
      if (d.keyword.startsWith('part')) {
        if (_inFormat(path) != _inFormat(target)) {
          add(
            d.line,
            '${d.keyword} через межу lib/core/format/: частина — це та сама '
            'бібліотека',
          );
        }
        continue;
      }
      final behind = _isBehindDoors(target);
      if (!_isArithmeticDoor(target) && !behind) continue;
      if (d.keyword == 'import') {
        if (!path.startsWith(formatDir)) {
          add(
            d.line,
            'арифметика Decimal поза lib/core/format/: число дає сервер, '
            'клієнт показує',
          );
        }
        continue;
      }
      final ok =
          behind &&
          switch (path) {
            clientDoor => d.tail == 'hide DecimalArithmetic, DecimalUnits',
            arithmeticDoor => d.tail == 'show DecimalArithmetic, DecimalUnits',
            _ => false,
          };
      if (!ok) {
        add(
          d.line,
          'експорт арифметики Decimal: лише decimal_arithmetic.dart; '
          'decimal.dart ховає DecimalArithmetic і DecimalUnits',
        );
      }
    }
  }
  return out;
}

/// Custom arithmetic around `Decimal` in [src] at [path] outside
/// `lib/core/format/`: an extension (or extension type) that names `Decimal`, a
/// `typedef` of it, an extension declaring an arithmetic operator on any type,
/// any `BigInt`.
List<Violation> decimalBypasses(String path, String src) {
  if (!path.startsWith('lib/') || path.startsWith(formatDir)) {
    return const [];
  }
  final code = blankCommentsAndStrings(src);
  final out = <Violation>[];
  void add(int offset, String message) =>
      out.add(Violation(path, lineOf(code, offset), message));
  for (final m in RegExp(r'\bBigInt\b').allMatches(code)) {
    add(m.start, 'BigInt поза lib/core/format/: сирі одиниці сум');
  }
  for (final m in RegExp(
    r'\btypedef\s+[A-Za-z_]\w*(?:<[^>]*>)?\s*=[^;]*\bDecimal\b',
  ).allMatches(code)) {
    add(m.start, 'typedef Decimal поза lib/core/format/');
  }
  for (final m in RegExp(r'(?<![\w$.])extension\b[^{;]*\{').allMatches(code)) {
    final header = code.substring(m.start, m.end);
    if (RegExp(r'\bDecimal\b').hasMatch(header)) {
      add(m.start, 'розширення Decimal поза lib/core/format/');
      continue;
    }
    final body = code.substring(m.end, closingOf(code, m.end - 1));
    if (RegExp(r'operator\s*(?:[+*/%]|~/|-\s*\(\s*[A-Za-z_])').hasMatch(body)) {
      add(
        m.start,
        'розширення з арифметичним оператором поза lib/core/format/',
      );
    }
  }
  return out;
}

/// What the body of the class `Decimal` in [src] must not declare: a binary
/// operator of arithmetic, a public `BigInt` (the minor units).
List<Violation> decimalClassOpen(String path, String src) {
  final code = blankCommentsAndStrings(src);
  final head = RegExp(r'\bclass\s+Decimal\b[^{]*\{').firstMatch(code);
  if (head == null) return [Violation(path, 1, 'немає класу Decimal')];
  final body = code.substring(head.end, closingOf(code, head.end - 1));
  return [
    for (final m in RegExp(
      r'operator\s*(?:[+*/%]|~/|-\s*\(\s*[A-Za-z_])|\bBigInt\??\s+(?:get\s+)?[a-z]\w*',
    ).allMatches(body))
      Violation(
        path,
        lineOf(code, head.end + m.start),
        'у класі Decimal — арифметика або сирі одиниці: їм місце в '
        'DecimalArithmetic / DecimalUnits',
      ),
  ];
}

/// Every violation of the rule in [src] at [path].
List<Violation> violations(String path, String src) => [
  ...clientAccounting(path, src),
  ...arithmeticDoors(path, src),
  ...decimalBypasses(path, src),
];

void main() {
  test('no-client-accounting: lib/ computes no amount', () {
    final places = [
      for (final (path, src) in libSources()) ...violations(path, src),
    ];
    expect(places, isEmpty, reason: places.join('\n'));
  });

  test('the class Decimal has no arithmetic and no public minor units', () {
    final path = '${decimalSrc}decimal.dart';
    final src = libSources().firstWhere((s) => s.$1 == path).$2;
    expect(decimalClassOpen(path, src), isEmpty);
    // And the scanner sees them.
    List<int> lines(String body) => [
      for (final v in decimalClassOpen(path, 'class Decimal {\n$body\n}'))
        v.line,
    ];
    expect(lines('Decimal operator +(Decimal o) => o;'), [2]);
    expect(lines('Decimal operator -(Decimal o) => o;'), [2]);
    expect(lines('Decimal operator *(Decimal o) => o;'), [2]);
    expect(lines('final BigInt units;'), [2]);
    expect(lines('BigInt get units => _units;'), [2]);
    expect(lines('Decimal operator -() => this;'), isEmpty);
    expect(lines('bool operator <(Decimal o) => true;'), isEmpty);
    expect(lines('final BigInt _units;'), isEmpty);
  });

  // Mutations: a file of a feature that would compile (with the analyzer
  // silent) and add amounts; each must fail the rule. M11 is about the trusted
  // zone, and M12–M13 are the same hole on another type.
  const feature = 'lib/features/zz_probe/probe_use.dart';
  void fails(String src, {String path = feature}) => expect(
    violations(path, src),
    isNotEmpty,
    reason: 'мутація пройшла правило:\n$src',
  );

  group('mutations of the URI of the arithmetic door', () {
    test("M1 'package:oblik/core/format/./decimal_arithmetic.dart'", () {
      fails("import 'package:oblik/core/format/./decimal_arithmetic.dart';");
    });
    test(
      "M2 'package:oblik/features/../core/format/decimal_arithmetic.dart'",
      () {
        fails(
          "import 'package:oblik/features/../core/format/"
          "decimal_arithmetic.dart';",
        );
      },
    );
    test("M3 a raw string r'…'", () {
      fails("import r'../../core/format/decimal_arithmetic.dart';");
    });
    test("M4 a triple-quoted string '''…'''", () {
      fails("import '''../../core/format/decimal_arithmetic.dart''';");
    });
    test(
      "M5 adjacent strings '../../core/format/' 'decimal_arithmetic.dart'",
      () {
        fails("import '../../core/format/' 'decimal_arithmetic.dart';");
      },
    );
    test('the same: a conditional URI, a percent escape, the library '
        'behind the doors, a feature exporting the door', () {
      fails(
        "import 'a.dart' if (dart.library.io) "
        "'../../core/format/decimal_arithmetic.dart';",
      );
      fails("import '../../core/format/decimal%5Farithmetic.dart';");
      fails("import 'package:oblik/core/format/src/./decimal.dart';");
      fails("export '../../core/format/decimal_arithmetic.dart';");
    });
  });

  group('mutations of own arithmetic around the class', () {
    test('M6 an extension on Decimal with an operator through int.parse', () {
      fails('''
extension ProbePlus on Decimal {
  Decimal operator +(Decimal o) => Decimal.fromInt(
    int.parse(movePoint(2).rescale(0).toString()) +
        int.parse(o.movePoint(2).rescale(0).toString()),
  ).movePoint(-2);
}''');
    });
    test('M7 BigInt.parse of the minor units', () {
      fails(
        'final d = BigInt.parse(a.movePoint(2).rescale(0).toString()) -\n'
        '    BigInt.parse(b.movePoint(2).rescale(0).toString());',
      );
    });
    test('M8 a name bound in brackets: final x = (double.parse(a))', () {
      fails('final x = (double.parse(a));\nfinal y = x + 1;');
    });
    test('M9 a getter: double get _v => double.parse(s)', () {
      fails('double get _v => double.parse(s);\nfinal y = _v * 2;');
    });
    test('M10 int.parse(a) + int.parse(b)', () {
      fails('final s = int.parse(a) + int.parse(b);');
    });
    test('M11 a part across the edge of lib/core/format/', () {
      fails(
        "part '../../features/zz_probe/probe_part.dart';",
        path: 'lib/core/format/probe.dart',
      );
      fails("part of '../../core/format/probe.dart';");
      fails('part of oblik.format;');
    });
    test('M12 an extension lending + to every type', () {
      fails('''
extension ProbeAny on Object {
  Decimal operator +(Object o) => Decimal.zero;
}''');
    });
    test('M13 an alias of Decimal and an extension on it', () {
      fails('typedef D = Decimal;');
      fails('extension type ProbeD(Decimal d) {}');
    });
  });

  test('the doors: what stays allowed', () {
    List<Violation> at(String path, String src) => violations(path, src);
    expect(at(feature, "import '../../core/format/decimal.dart';"), isEmpty);
    expect(
      at(feature, "// import '../../core/format/decimal_arithmetic.dart';"),
      isEmpty,
    );
    expect(
      at(
        'lib/core/format/formatters.dart',
        "import 'decimal_arithmetic.dart';",
      ),
      isEmpty,
    );
    expect(
      at(
        clientDoor,
        "export 'src/decimal.dart' hide DecimalArithmetic, DecimalUnits;",
      ),
      isEmpty,
    );
    expect(
      at(
        arithmeticDoor,
        "export 'src/decimal.dart' show DecimalArithmetic, DecimalUnits;",
      ),
      isEmpty,
    );
    expect(
      at(
        'lib/features/documents/x/a.dart',
        "part 'b.dart';\npart of 'c.dart';",
      ),
      isEmpty,
    );
    expect(
      at('test/support/fixtures.dart', "import 'x/decimal_arithmetic.dart';"),
      isEmpty,
    );
    // An export opens the arithmetic to every importer, so only the two doors
    // may export, as they are.
    expect(
      at(
        'lib/core/format/formatters.dart',
        "export 'decimal_arithmetic.dart';",
      ),
      hasLength(1),
    );
    expect(
      at(clientDoor, "export 'src/decimal.dart' hide DecimalArithmetic;"),
      hasLength(1),
    );
    expect(at(clientDoor, "export 'src/decimal.dart';"), hasLength(1));
    // An extension without arithmetic and a class operator over counts.
    expect(
      at(feature, 'extension X on String {\n  bool get blank => isEmpty;\n}'),
      isEmpty,
    );
    expect(at(feature, 'class C {\n  C operator +(C o) => C();\n}'), isEmpty);
  });

  test('the scanner: arithmetic over parsed numbers, not the layout', () {
    List<int> lines(String src) => [
      for (final v in clientAccounting(feature, src)) v.line,
    ];
    expect(lines('final v = double.tryParse(x) ?? 0;\nfinal y = v * 2;'), [2]);
    expect(
      lines('final t = rows.fold<double>(0, (s, a) => s + double.parse(a));'),
      [1],
    );
    expect(lines('final s = num.parse(a) - num.parse(b);'), [1]);
    expect(
      lines('double v(String s) => double.parse(s);\nfinal y = v(a) / 2;'),
      [2],
    );
    expect(lines('final double w;\nfinal x = w * 2 + gap;'), isEmpty);
    expect(lines("Text('Сума - різниця * 2')"), isEmpty);
    // A name from int.parse is a count, a month, an index of a row.
    expect(lines('final month = int.parse(p);\nfinal i = month - 1;'), isEmpty);
    // comparisons, counts, a comment
    expect(lines('if (double.parse(a) > 0) {}'), isEmpty);
    expect(lines('final n = items.fold(0, (a, b) => a + b.count);'), isEmpty);
    expect(lines('// s + double.parse(a)'), isEmpty);
    // The generic widgets and the shell are the client too (the sums of
    // `MatrixGrid`); only the formatting is outside the rule.
    for (final path in [
      'lib/core/ui/matrix_grid/matrix_cells.dart',
      'lib/shell/x.dart',
      'lib/core/models/x.dart',
    ]) {
      expect(
        clientAccounting(
          path,
          'double sumOf(List<String> v) {\n'
          '  var total = 0.0;\n'
          '  for (final s in v) {\n'
          '    total += double.parse(s);\n'
          '  }\n'
          '  return total;\n'
          '}',
        ),
        hasLength(1),
        reason: path,
      );
    }
    expect(
      clientAccounting(
        'lib/core/format/x.dart',
        'final t = a + double.parse(b);',
      ),
      isEmpty,
    );
  });
}
