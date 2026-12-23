import '../../core/json.dart';
import '../../core/models/models.dart';

/// The data a [TableSectionGrid] edits: the table parts of a document
/// (`DocumentEditor`) or of a catalog item (`CatalogTableSource`).
///
/// The grid reads the rows and the field errors through it and sends every edit
/// to it; the owner rebuilds the grid after a change. The reads must reflect an
/// edit immediately (the grid selects the inserted row right after [addRow]).
abstract interface class TableGridSource {
  /// Form values outside the tables (the document header, the data of a catalog
  /// item). A column whose `visibleWhen` names one of them is shown only while
  /// the condition holds. Every edit yields a new object.
  JsonMap get formValues;

  /// Rows of [table]; empty when it has none.
  List<DocRow> rows(String table);

  /// Field-level messages of the last failed check, keyed by path
  /// (`goods[2].qty`, `materials[0].item`).
  Map<String, String> get fieldErrors;

  /// Field states of the object, as decided by the server (`fieldStates`): a
  /// read-only table part, a hidden, required or read-only cell.
  FieldStates get fieldStates;

  /// Inserts an empty row (with the field defaults) and returns its index.
  int addRow(String table, {int? at});

  /// Inserts a copy of row [index] right after it (F9) and returns the index of
  /// the copy, or -1 if there is no such row. The copy carries every value of
  /// the row, including the display texts of its references; the server
  /// recalculates it like any changed row.
  int copyRow(String table, int index);

  void removeRow(String table, int index);

  void moveRow(String table, int from, int to);

  /// Sets a cell; [repr] is the display text of a reference. A [commit]ted
  /// change goes to the server's links (recalc, `choice.links.calculate`).
  void setCell(
    String table,
    int row,
    String field,
    Object? value, {
    String? repr,
    bool commit = true,
  });

  /// Context of the choice parameters of a cell: the server filters the
  /// picker by the form values and this row.
  ChoiceRequest choiceFor(String table, int row, String field);
}
