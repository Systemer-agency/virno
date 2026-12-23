import 'package:flutter/foundation.dart';

/// Where the keyboard was in a form before a save: a field ([field]: in a
/// document header, «Коментар», a field of a catalog item card), the cell of
/// [table] in [row] and column [field], or the cell of matrix [table] in row
/// [rowKey] (the value of `rowsBy`: the employee) and column [field] (the value
/// of `colsBy`: the day). The first save of a new document or catalog item
/// gives it its own address, where the form is a new page; that page takes the
/// keyboard back to this place.
@immutable
class FormFocusPlace {
  const FormFocusPlace.field(String this.field)
    : table = null,
      row = 0,
      rowKey = null;
  const FormFocusPlace.cell(String this.table, this.row, this.field)
    : rowKey = null;
  const FormFocusPlace.matrix(
    String this.table,
    String this.rowKey,
    String this.field,
  ) : row = 0;

  final String? table;
  final int row;
  final String? field;

  /// The row of a matrix by its value: its place may move once the server
  /// answers (the rows of the matrix are sorted by name).
  final String? rowKey;
}
