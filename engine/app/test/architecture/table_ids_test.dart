// Every table of the client has an id: under it the table keeps the column
// widths the user has set, its sort and its layout, and a script finds it in
// the semantics tree. Without an id, a table would forget the widths as soon as
// the page was closed (the lines of a bank statement, the steps of the
// closing).
import 'package:flutter_test/flutter_test.dart';

import 'source_scanner.dart';

/// The class itself: its constructor is not a table.
const _engine = 'lib/core/ui/dense_table/dense_table.dart';

const _ids = ['sortPrefsId', 'columnsPrefsId', 'semanticsId'];

List<Violation> scan(String path, String source) {
  if (path == _engine) return const [];
  final src = blankCommentsAndStrings(source);
  return [
    for (final (at, open) in callsOf(src, 'DenseTable'))
      if (namedArgsAt(src, open) case final args
          when !_ids.any(args.containsKey))
        Violation(
          path,
          lineOf(src, at),
          'DenseTable without an id forgets the widths of its columns: give '
          'it semanticsId (or sortPrefsId, columnsPrefsId)',
        ),
  ];
}

void main() {
  test('every table keeps the widths of its columns under an id', () {
    final found = [for (final (path, src) in libSources()) ...scan(path, src)];
    expect(found, isEmpty, reason: found.join('\n'));
  });

  test('the scanner', () {
    List<int> lines(String src) => [
      for (final v in scan('lib/features/x.dart', src)) v.line,
    ];
    expect(lines('DenseTable<Row>(rows: rows, columns: [c(id: 1)])'), [1]);
    expect(
      lines("DenseTable<Row>(rows: rows, semanticsId: 'bank.lines')"),
      isEmpty,
    );
    expect(lines("DenseTable(sortPrefsId: 'x', rows: rows)"), isEmpty);
    expect(lines('// DenseTable(rows: rows)'), isEmpty);
  });
}
