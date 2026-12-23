// `no-local-doc-build`: a document the client opens is the server's draft.
// `doc.new` returns the draft with what the server derives (defaults, dependent
// fields, rows). A value the client then puts into the header
// (`withHeaderValue`) changes what the server would derive from it (the days of
// a vacation from its dates, the rows of a schedule from its year), so before
// the form shows the draft, it goes through the server again: through
// `docRecalc` (`doc.recalculate {changed}`) or a command of the type
// (`docCommand`, `fill`). A draft filled in Dart and opened as it is shows
// numbers the server never computed. Rows are values too: a row the client
// inserts (`withRowInserted`) or a cell it writes (`withCell`) changes the
// totals the server derives from the table, such as the number of items of a
// planned cost.
//
// A violation is a call of `docNew(` whose block then puts a value into the
// header or the tables and does not call `docRecalc(` / `docCommand(` after the
// last such value. Zero violations everywhere, with no pending zone.
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The innermost block `{…}` of [code] that contains [offset]: its `{` and
/// its `}`.
(int, int) enclosingBlock(String code, int offset) {
  var depth = 0;
  for (var i = offset; i >= 0; i--) {
    final c = code[i];
    if (c == '}') depth++;
    if (c == '{') {
      if (depth == 0) return (i, closingOf(code, i));
      depth--;
    }
  }
  return (0, code.length);
}

/// The local builds of a document of [src] at [path].
List<Violation> localDocBuilds(String path, String src) {
  final code = blankCommentsAndStrings(src);
  final out = <Violation>[];
  for (final m in RegExp(r'(?<![\w])docNew\s*\(').allMatches(code)) {
    final at = m.start;
    final (_, end) = enclosingBlock(code, at);
    var rest = code.substring(at, end);
    // A value put into the argument of the server's recalculation is
    // recalculated: the arguments of `docRecalc(` / `docCommand(` blanked.
    for (final r in RegExp(r'\b(docRecalc|docCommand)\s*\(').allMatches(rest)) {
      final close = closingOf(rest, r.end - 1);
      rest = rest.replaceRange(r.end, close, ' ' * (close - r.end));
    }
    final filled = RegExp(r'\.(withHeaderValue|withRowInserted|withCell)\(')
        .allMatches(rest)
        .lastOrNull;
    if (filled == null) continue;
    final after = rest.substring(filled.end);
    if (RegExp(r'\b(docRecalc|docCommand)\(').hasMatch(after)) continue;
    out.add(
      Violation(
        path,
        lineOf(code, at),
        'документ з docNew заповнено в клієнті й відкрито без сервера: '
        'docRecalc(doc) після останнього заповнення',
      ),
    );
  }
  return out;
}

void main() {
  test('no-local-doc-build: a draft filled by the client goes through the '
      'server before the form shows it', () {
    final found = [
      for (final (path, src) in libSources())
        if (!path.endsWith('.g.dart')) ...localDocBuilds(path, src),
    ];
    expect(found, isEmpty, reason: found.join('\n'));
  });

  test('the scanner', () {
    List<int> lines(String src) => [
      for (final v in localDocBuilds('lib/x.dart', src)) v.line,
    ];
    expect(
      lines(
        'Future<void> a() async {\n  var doc = await api.docNew(t, org);\n'
        "  doc = doc.withHeaderValue('days', 3);\n  open(doc);\n}",
      ),
      [2],
    );
    expect(
      lines(
        'Future<void> a() async {\n  var doc = await api.docNew(t, org);\n'
        "  doc = doc.withHeaderValue('year', y);\n"
        "  doc = await api.docRecalc(doc, changed: const ['year']);\n"
        '  open(doc);\n}',
      ),
      isEmpty,
    );
    expect(
      lines(
        'Future<void> a() async {\n  var doc = await api.docNew(t, org);\n'
        "  doc = doc.withHeaderValue('year', y);\n"
        "  doc = await api.docCommand('x.fill', doc);\n}",
      ),
      isEmpty,
    );
    // The value goes into the recalculation itself.
    expect(
      lines(
        'Future<void> a() async {\n  final blank = await api.docNew(t, org);\n'
        '  final doc = await api.docRecalc(\n'
        "    blank.withHeaderValue('contract', id),\n"
        "    changed: const ['contract'],\n  );\n}",
      ),
      isEmpty,
    );
    // A value after the recalculation is filled locally again.
    expect(
      lines(
        'Future<void> a() async {\n  var doc = await api.docNew(t, org);\n'
        "  doc = await api.docRecalc(doc.withHeaderValue('a', 1));\n"
        "  doc = doc.withHeaderValue('b', 2);\n}",
      ),
      [2],
    );
    // Rows inserted by the client are values the server derives totals from.
    expect(
      lines(
        'Future<void> a() async {\n  var doc = await api.docNew(t, org);\n'
        "  doc = doc.withRowInserted('rows', 0, {'amount': '1'});\n"
        '  open(doc);\n}',
      ),
      [2],
    );
    expect(
      lines(
        'Future<void> a() async {\n  var doc = await api.docNew(t, org);\n'
        "  doc = doc.withCell('rows', 0, 'amount', '1');\n"
        '  doc = await api.docRecalc(doc);\n  open(doc);\n}',
      ),
      isEmpty,
    );
    // The draft as the server gave it.
    expect(
      lines('Future<void> a() async {\n  open(await api.docNew(t, org));\n}'),
      isEmpty,
    );
    // Another block's value is not this draft's.
    expect(
      lines(
        'Future<void> a() async {\n  open(await api.docNew(t, org));\n}\n'
        "void b(Document d) {\n  d.withHeaderValue('x', 1);\n}",
      ),
      isEmpty,
    );
  });
}
