// `payer-kind-texts`: a text the accountant reads that depends on the kind of
// payer comes from the server: the wordings of a field (`FieldMeta.wordings`,
// `fieldStates.<field>.label` / `.help`), the label of a menu entry or a
// method's response. It never comes from the client choosing between two
// literals. A text chosen in Dart by `isFop ? 'РНОКПП' : 'Код ЄДРПОУ'` is a
// second home for a rule of the server: the client does not see a third kind of
// payer, a new group or a new declaration form, and a legal entity on the
// single tax is told about the income book of a ФОП.
//
// A violation, in `lib/` (outside the generated files), is:
// * a conditional expression `c ? a : b` (on one line or several, also inside
//   an interpolation) whose condition names the kind of payer (`isFop`,
//   `isLegal`, `fop`, `legal`, `OrgKind…`) and one of whose branches has a
//   string literal with a word (Cyrillic);
// * a `switch` on the kind of payer (its subject names the kind, or its cases
//   are `OrgKind.…`) with such a literal in its body.
//
// Zero violations everywhere, with no list of exceptions.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// A name in code for the kind of payer.
final _kind = RegExp(
  r'(?<![\w$])(isFop|isLegal|isLegalEntity|fop|legal|OrgKind)(?![\w$])',
);

/// A case of a switch over [OrgKind].
final _kindCase = RegExp(r'OrgKind\.\w+\s*(=>|:|\|\|)');

/// A word for the reader.
final _word = RegExp('[А-Яа-яЇїІіЄєҐґ]');

/// A conditional `?`: dart format puts a space (or a line break) on both
/// sides; `?.`, `??`, `?[`, a nullable type `int?` and a null-aware element
/// `?value` have none on one side.
final _conditional = RegExp(r'(?<=\s)\?(?=\s)');

/// Whether a `=` at [i] of [s] is an assignment (not `==`, `!=`, `<=`, `>=`,
/// `=>`).
bool _assignment(String s, int i) {
  final prev = i > 0 ? s[i - 1] : '';
  final next = i + 1 < s.length ? s[i + 1] : '';
  if (next == '=' || next == '>') return false;
  return prev.isEmpty || !'=!<>'.contains(prev);
}

/// Where the condition of the conditional `?` at [q] of the blanked [s]
/// begins: walking back to the start of the expression.
int _conditionStart(String s, int q) {
  var depth = 0;
  for (var i = q - 1; i >= 0; i--) {
    final c = s[i];
    if (c == ')' || c == ']' || c == '}') {
      depth++;
    } else if (c == '(' || c == '[' || c == '{') {
      if (depth == 0) return i + 1;
      depth--;
    } else if (depth == 0) {
      if (c == ',' || c == ';' || c == ':') return i + 1;
      if (c == '?' && _conditional.matchAsPrefix(s, i) != null) return i + 1;
      if (c == '>' && i > 0 && s[i - 1] == '=') return i + 1;
      if (c == '=' && _assignment(s, i)) return i + 1;
      if (s.startsWith('return', i) &&
          (i == 0 || !RegExp(r'[\w$]').hasMatch(s[i - 1]))) {
        return i + 6;
      }
    }
  }
  return 0;
}

/// Where the branches of the conditional `?` at [q] of the blanked [s] end.
int _branchesEnd(String s, int q) {
  var depth = 0;
  var nested = 0;
  var inElse = false;
  for (var i = q + 1; i < s.length; i++) {
    final c = s[i];
    if (c == '(' || c == '[' || c == '{') {
      depth++;
    } else if (c == ')' || c == ']' || c == '}') {
      if (depth == 0) return i;
      depth--;
    } else if (depth == 0) {
      if (c == ',' || c == ';') return i;
      if (c == '?' && _conditional.matchAsPrefix(s, i) != null) nested++;
      if (c == ':' && !(i + 1 < s.length && s[i + 1] == ':')) {
        if (nested > 0) {
          nested--;
        } else if (inElse) {
          return i;
        } else {
          inElse = true;
        }
      }
    }
  }
  return s.length;
}

/// The violations in [src] at [path].
List<Violation> payerKindTexts(String path, String src) {
  final out = <Violation>[];
  _scan(path, src, 0, src, out);
  return out;
}

/// Scans [code] (a whole file, or an interpolation of it starting at
/// [base]); [file] is the whole source, for the line numbers.
void _scan(
  String path,
  String code,
  int base,
  String file,
  List<Violation> out,
) {
  final kept = blankComments(code);
  final bare = blankCommentsAndStrings(code);
  final literals = stringLiterals(code).toList();
  void report(int from, int to, String what) {
    for (final l in literals) {
      if (l.start >= from && l.start < to && _word.hasMatch(l.value)) {
        out.add(
          Violation(
            path,
            lineOf(file, base + l.start),
            '$what: текст за видом платника — з метаданих чи відповіді сервера',
          ),
        );
        return;
      }
    }
  }

  for (final m in _conditional.allMatches(bare)) {
    final q = m.start;
    final from = _conditionStart(bare, q);
    if (!_kind.hasMatch(kept.substring(from, q))) continue;
    report(q, _branchesEnd(bare, q), 'умовний вираз за видом платника');
  }
  for (final m in RegExp(r'(?<![\w$])switch\s*\(').allMatches(bare)) {
    final open = m.end - 1;
    final close = closingOf(bare, open);
    final body = bare.indexOf('{', close);
    if (body < 0) continue;
    final end = closingOf(bare, body);
    final subject = kept.substring(open, close);
    if (!_kind.hasMatch(subject) &&
        !_kindCase.hasMatch(kept.substring(body, end))) {
      continue;
    }
    report(body, end, 'switch за видом платника');
  }
  // A conditional inside an interpolation of a string.
  for (final l in literals) {
    final v = l.value;
    var i = v.indexOf(r'${');
    while (i >= 0) {
      final close = closingOf(v, i + 1);
      _scan(path, v.substring(i + 2, close), base + l.start + i + 2, file, out);
      i = close < v.length ? v.indexOf(r'${', close) : -1;
    }
  }
}

void main() {
  test(
    'payer-kind-texts: no text of the client chosen by the kind of payer',
    () {
      final places = [
        for (final (path, src) in libSources())
          if (!path.endsWith('.g.dart')) ...payerKindTexts(path, src),
      ];
      expect(places, isEmpty, reason: places.join('\n'));
    },
  );

  test('the scanner: what it finds and what it skips', () {
    List<int> lines(String src) => [
      for (final v in payerKindTexts('lib/x.dart', src)) v.line,
    ];
    // found
    expect(lines("final a = isFop ? 'РНОКПП' : 'Код ЄДРПОУ';"), [1]);
    expect(lines("Text(d.isFop ? 'ФОП' : name)"), [1]);
    expect(lines("f(hint: fop ? '10 цифр' : '8 цифр', x: 1)"), [1]);
    expect(
      lines('''
final t = profile.isFop
    ? 'Єдиний податок'
    : 'Фінансовий результат';'''),
      [2],
    );
    expect(lines("return kind == OrgKind.legal ? x : 'Підприємство';"), [1]);
    expect(lines(r"final s = 'Код ${isFop ? 'РНОКПП' : 'ЄДРПОУ'}';"), [1]);
    expect(
      lines('''
Text('Скасовано. '
    '\${profile.isFop // a comment (with a bracket)
        ? 'Податок' : 'Прибуток'} знову.')'''),
      [3],
    );
    expect(
      lines('''
String t(OrgKind k) => switch (k) {
  OrgKind.fop => 'ФОП',
  OrgKind.legal => 'ТОВ',
};'''),
      [2],
    );
    expect(lines("switch (d.isFop) { true => 'Так', false => x }"), [1]);
    // skipped
    expect(lines('final a = isFop ? fopLabel : legalLabel;'), isEmpty);
    expect(lines("final a = group3 ? 'Ставка 15 %' : 'Понад ліміт';"), isEmpty);
    expect(lines("final a = isFop ? 'fop' : 'llc';"), isEmpty);
    expect(lines("// isFop ? 'РНОКПП' : 'Код'\nfinal a = 1;"), isEmpty);
    expect(lines("final a = b?.isFop ?? false; final t = 'Текст';"), isEmpty);
    expect(lines("final m = {'fop': ?x}; final t = c ? 'А' : 'Б';"), isEmpty);
    expect(lines("f(fop: isFop, label: ok ? 'Так' : 'Ні')"), isEmpty);
    expect(
      lines(
        "switch (step) { case Step.a: return 'Крок'; default: return ''; }",
      ),
      isEmpty,
    );
    expect(lines("final fopOpening = ok ? 'Так' : 'Ні';"), isEmpty);
  });
}
