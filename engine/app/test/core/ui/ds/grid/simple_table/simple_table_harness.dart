import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `SimpleTable`: a small static table inside a page.
class SimpleTableHarness extends Harness {
  SimpleTableHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SimpleTableHarness>(
    'мала таблиця',
    _isSimple,
    SimpleTableHarness.new,
  );

  static bool _isSimple(Widget w) => w is SimpleTable;

  SimpleTable get _table => widgetAs<SimpleTable>();

  List<String> get columns => [for (final c in _table.columns) c.label];

  int get rowCount => _table.rows.length;

  bool get _hasHeader => _table.columns.any((c) => c.label.isNotEmpty);

  Element get _tableElement {
    for (final d in descendantsOf(element)) {
      if (d.widget is Table) return d;
    }
    throw HarnessFailure('$description: немає Table.');
  }

  /// The text of the cell at [row] (from 0, without the header) and
  /// [column] (its label or index as a string).
  String cell(int row, Object column) {
    final c = column is int ? column : columns.indexOf(column.toString());
    if (c < 0) {
      throw HarnessFailure(
        '$description: немає колонки «$column». Є: ${shortList(columns)}.',
      );
    }
    final cells = childrenOf(_tableElement);
    final index = (row + (_hasHeader ? 1 : 0)) * columns.length + c;
    if (index >= cells.length) {
      throw HarnessFailure('$description: немає рядка ${row + 1}.');
    }
    return textsUnder(cells[index]).join(' ');
  }

  /// The text of the cell at [row] in the column named [id] in the
  /// semantics tree (`SimpleColumn.id`: `grid:<table>/<row>/<id>`).
  String cellById(int row, String id) {
    final ids = [for (final c in _table.columns) c.id];
    final c = ids.indexOf(id);
    if (c < 0) {
      throw HarnessFailure(
        '$description: немає колонки з іменем «$id». '
        'Є: ${shortList(ids.whereType<String>())}.',
      );
    }
    return cell(row, c);
  }

  /// What the cell at [row] in column [id] says in the semantics tree at its
  /// address `grid:<table>/<row>/<id>`, which is what a browser script and a
  /// screen reader read there.
  String spokenById(int row, String id) =>
      semanticsTextOf('grid:${_table.semanticsId}/$row/$id');

  /// The laid-out width of [column] (its label or index as a string).
  double columnWidth(Object column) {
    final c = column is int ? column : columns.indexOf(column.toString());
    if (c < 0) {
      throw HarnessFailure(
        '$description: немає колонки «$column». Є: ${shortList(columns)}.',
      );
    }
    final box = childrenOf(_tableElement)[c].renderObject;
    return box is RenderBox ? box.size.width : 0;
  }

  /// The laid-out width of the whole table.
  double get width {
    final box = _tableElement.renderObject;
    return box is RenderBox ? box.size.width : 0;
  }

  /// The texts of a row.
  List<String> rowTexts(int row) => [
    for (var c = 0; c < columns.length; c++) cell(row, c),
  ];
}

/// `SimpleCell`: the text of a `SimpleTable` cell, aligned and styled by
/// its column.
class SimpleCellHarness extends Harness {
  SimpleCellHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SimpleCellHarness>(
    'клітинка малої таблиці',
    _isCell,
    SimpleCellHarness.new,
  );

  static bool _isCell(Widget w) => w is SimpleCell;

  SimpleCell get _cell => widgetAs<SimpleCell>();

  int get indent => _cell.indent;

  /// Whether the text can be selected (`SimpleTable.selectable`).
  bool get isSelectable => count(WidgetHarness.ofType<SelectableText>()) > 0;

  /// The alignment of the text (right for a numeric column).
  TextAlign? get textAlign => isSelectable
      ? first(WidgetHarness.ofType<SelectableText>())
            .widgetAs<SelectableText>()
            .textAlign
      : first(WidgetHarness.ofType<Text>()).widgetAs<Text>().textAlign;
}
