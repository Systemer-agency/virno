// Architecture guard for grids («Таблиці»): every grid gets its header, rows,
// selection, stripes and footer from lib/core/ui/ds/grid/. A feature that
// builds a raw Flutter `Table`, paints a grid color itself or computes a
// table's height from its rows by hand fails here; the failure names the file,
// the line and the component to use.
//
// Like field_style_test.dart, the scanner reads the source with comments and
// string contents blanked out.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'field_style_test.dart' show Violation, blankCommentsAndStrings;

/// The design-system home: the only place that styles grids.
const _dsDir = 'lib/core/ui/ds/';

/// The theme defines the grid colours (`AccountingColors`) and the legacy
/// aliases of the grid heights.
const _themeFile = 'lib/core/theme/app_theme.dart';

/// The grid engines lay out and scroll rows, so they may use the row and header
/// heights (`DsSize.gridRow`) in those calculations, but they still take
/// every style from `GridStyle`.
const engines = {
  'lib/core/ui/dense_table/dense_table.dart',
  'lib/features/reports/report_table.dart',
  'lib/features/documents/table_section_grid.dart',
  // A table part described as a matrix (`TableMeta.shape`).
  'lib/core/ui/matrix_grid/matrix_grid.dart',
};

/// Constructors replaced by the design system, with the replacement.
const _forbiddenCalls = {
  'Table': 'SimpleTable (a small table) or KeyValueList (label / value)',
  'TableRow': 'SimpleTable (a small table) or KeyValueList (label / value)',
};

/// The theme's grid colors: a feature takes them from `GridStyle` instead.
/// `DsSize.gridHeader` is a height ([_gridHeight]), not a colour.
final _gridColour = RegExp(
  r'(?<!\bDsSize)\.(gridHeader|gridStripe|gridSelection)\b',
);

/// A row struck through by hand: a row marked for deletion looks the same
/// in every list (`GridStyle.deletedRowText`).
final _strikeThrough = RegExp(r'\bTextDecoration\.lineThrough\b');

/// Grid heights: only the engines (and the design system) use them.
final _gridHeight = RegExp(
  r'\b(AppTheme\.(rowHeight|headerHeight)|'
  r'DsSize\.(gridRow|gridHeader)|'
  r'DsGrid\.(rowHeight|headerHeight|footerHeight|'
  r'groupHeaderHeight|heightFor))\b',
);

/// A height computed from a number of rows: `28.0 * (rows.length + 2)`,
/// `(rows.length.clamp(1, 12) + 1) * 34.0`.
final _rowMaths = RegExp(
  r'\b\d+(\.\d+)?\s*\*\s*\(?\s*[\w.]+\.length\b|'
  r'\.length\b[^;\n]*?\)\s*\*\s*\d',
);

/// Style written by hand inside an engine: font sizes, literal paddings,
/// tooltip delays — all of them are grid tokens.
final _engineLiteral = RegExp(
  r'\bfontSize\s*:|'
  r'EdgeInsets\.(all|symmetric|only|fromLTRB)\(\s*(horizontal:\s*|vertical:\s*)?\d|'
  r'Duration\(\s*milliseconds\s*:',
);

int _lineOf(String src, int offset) =>
    '\n'.allMatches(src.substring(0, offset)).length + 1;

/// All violations in one file's source; [path] is relative to `engine/app/`.
List<Violation> scan(String path, String source) {
  if (path.startsWith(_dsDir) || path == _themeFile) return const [];
  final src = blankCommentsAndStrings(source);
  final found = <Violation>[];
  void report(int offset, String message) =>
      found.add(Violation(path, _lineOf(src, offset), message));

  for (final MapEntry(key: call, value: instead) in _forbiddenCalls.entries) {
    final re = RegExp('(?<![\\w.])$call\\s*\\(');
    for (final m in re.allMatches(src)) {
      report(m.start, '$call outside the design system: use $instead');
    }
  }
  for (final m in _gridColour.allMatches(src)) {
    report(m.start, 'grid colour ${m[1]} by hand: use GridStyle');
  }
  for (final m in _strikeThrough.allMatches(src)) {
    report(m.start, 'row struck through by hand: use GridStyle.deletedRowText');
  }
  if (!engines.contains(path)) {
    for (final m in _gridHeight.allMatches(src)) {
      report(
        m.start,
        '${m[1]} outside the grid engines: size a table by its rows with '
        'DenseTable(maxVisibleRows:)',
      );
    }
  }
  for (final m in _rowMaths.allMatches(src)) {
    report(
      m.start,
      'table height computed from its rows: use DenseTable(maxVisibleRows:)',
    );
  }
  if (engines.contains(path)) {
    for (final m in _engineLiteral.allMatches(src)) {
      report(m.start, 'hand-written grid style: use DsGrid / GridStyle');
    }
  }
  return found;
}

void main() {
  group('scanner', () {
    List<String> messages(String code, {String path = 'lib/features/x.dart'}) =>
        [for (final v in scan(path, code)) v.message];

    test('reports raw tables, grid colours and row maths', () {
      expect(messages('final t = Table(children: [TableRow(children: [])]);'), [
        contains('SimpleTable'),
        contains('SimpleTable'),
      ]);
      expect(messages('Container(color: scheme.gridStripe);'), [
        contains('GridStyle'),
      ]);
      expect(
        messages(
          'rowTextStyle: (c, d) => d.deletionMark ? const TextStyle('
          'decoration: TextDecoration.lineThrough) : null,',
        ),
        [contains('GridStyle.deletedRowText')],
      );
      expect(messages('SizedBox(height: DsSize.gridHeader + 2, child: t);'), [
        contains('maxVisibleRows'),
      ]);
      expect(messages('SizedBox(height: 28.0 * (rows.length + 2));'), [
        contains('maxVisibleRows'),
      ]);
      expect(
        messages('SizedBox(height: (r.length.clamp(1, 12) + 1) * 34.0 + 8);'),
        [contains('maxVisibleRows')],
      );
      expect(
        messages(
          'Text("a", style: TextStyle(fontSize: 12));',
          path: 'lib/core/ui/dense_table/dense_table.dart',
        ),
        [contains('DsGrid')],
      );
      expect(
        messages(
          'Padding(padding: const EdgeInsets.symmetric(horizontal: 6));',
          path: 'lib/features/documents/table_section_grid.dart',
        ),
        [contains('DsGrid')],
      );
    });

    test(
      'ignores the design system, engines maths, strings and lookalikes',
      () {
        expect(
          messages('''
          // Table(children: []) in a comment
          final s = 'Table(';
          SimpleTable(columns: c, rows: r);
          DataTableSource();
          final n = items.length * 2;
          final w = level * DsGrid.treeIndent;''', path: 'lib/features/x.dart'),
          isEmpty,
        );
        expect(
          messages(
            'final top = row * DsSize.gridRow;',
            path: 'lib/features/reports/report_table.dart',
          ),
          isEmpty,
        );
        expect(
          messages(
            'Table(children: []); Text("", style: TextStyle(fontSize: 12));',
            path: 'lib/core/ui/ds/grid/simple_table/simple_table.dart',
          ),
          isEmpty,
        );
      },
    );
  });

  test('grids take their look from lib/core/ui/ds/', () {
    final violations = <Violation>[];
    for (final f in Directory(
      'lib',
    ).listSync(recursive: true).whereType<File>()) {
      if (!f.path.endsWith('.dart')) continue;
      final path = f.path.replaceAll(r'\', '/');
      violations.addAll(scan(path, f.readAsStringSync()));
    }
    if (violations.isNotEmpty) {
      fail(
        'Grids get their look from lib/core/ui/ds/grid/:\n'
        '${violations.join('\n')}',
      );
    }
  });

  // A feature's column states what it holds (`ColumnRole`), never how many
  // pixels it takes: the width of an amount, a date or a code is measured from
  // its values, and text columns share the rest. `GridColumn` has no `width` /
  // `minWidth` (the compiler rejects them), and this guard keeps them from
  // coming back. There is no list of exceptions.
  test('a column of a grid has a role, not pixels', () {
    final source = blankCommentsAndStrings(
      File('lib/core/ui/dense_table/dense_table.dart').readAsStringSync(),
    );
    final start = source.indexOf('const GridColumn({');
    expect(start, isNot(-1), reason: 'конструктор GridColumn');
    final end = source.indexOf('})', start);
    final params = source.substring(start, end);
    for (final pixels in const ['this.width', 'this.minWidth']) {
      expect(
        params.contains(pixels),
        isFalse,
        reason:
            'GridColumn: `$pixels` — колонка оголошує роль (ColumnRole), а '
            'не пікселі',
      );
    }
    expect(params, contains('required this.id'));
    expect(params, contains('this.role'));
  });
}
