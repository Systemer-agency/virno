import '../../core/json.dart';
import '../../core/models/models.dart';
import 'document_editor.dart';
import 'table_grid_source.dart';

/// A table part of a document whose «Аналітика» (or «Адреса витрат») block
/// appears as columns, one per type that the organization keeps on the date of
/// the document. The column of a type is a reference to its value, headed by
/// the name of the type ([AnalyticsField.label]). Its path matches the path in
/// server errors (`services[3].analytics.projects.project`), so a rejection
/// puts the cursor into the cell. The document keeps the block as the server
/// reads it: an edit of a column goes back into the block of the row
/// ([DocumentEditor.setBlockField]). The editor handles everything else.
class AnalyticsGridSource implements TableGridSource {
  AnalyticsGridSource({
    required this.editor,
    required this.table,
    required this.blocks,
    required this.names,
    this.accounts = const {},
  }) : view = TableMeta(
         name: table.name,
         label: table.label,
         fields: blocks.expandColumns(table.fields, accounts: accounts),
         shape: table.shape,
       );

  final DocumentEditor editor;

  /// The table part as the metadata describe it (the block whole).
  final TableMeta table;

  /// The table part the grid shows: the block as the columns of its types.
  final TableMeta view;

  final AnalyticsBlocks blocks;

  /// Looks up the name of a value that the form did not choose itself (read
  /// once).
  final String? Function(String id) names;

  /// The chart of accounts, for the subconto of the account of a «Адреса
  /// витрат».
  final Map<String, AccountMeta> accounts;

  List<DocRow>? _rowsOf;
  List<DocRow> _rows = const [];

  @override
  JsonMap get formValues => editor.formValues;

  @override
  List<DocRow> rows(String t) {
    final base = editor.rows(t);
    if (t != table.name) return base;
    if (!identical(_rowsOf, base)) {
      _rowsOf = base;
      _rows = [
        for (final r in base)
          blocks.flatten(r, table.fields, accounts: accounts, names: names),
      ];
    }
    return _rows;
  }

  @override
  Map<String, String> get fieldErrors => editor.fieldErrors;

  @override
  FieldStates get fieldStates => editor.fieldStates;

  @override
  int addRow(String t, {int? at}) => editor.addRow(t, at: at);

  @override
  int copyRow(String t, int index) => editor.copyRow(t, index);

  @override
  void removeRow(String t, int index) => editor.removeRow(t, index);

  @override
  void moveRow(String t, int from, int to) => editor.moveRow(t, from, to);

  @override
  void setCell(
    String t,
    int row,
    String field,
    Object? value, {
    String? repr,
    bool commit = true,
  }) {
    if (editor.setBlockField(
      t,
      row,
      field,
      value,
      repr: repr,
      commit: commit,
      accounts: accounts,
    )) {
      return;
    }
    editor.setCell(t, row, field, value, repr: repr, commit: commit);
  }

  /// A choice in a column of a type names the block of the column
  /// (`drAnalytics`), because the server knows the block, not the columns of
  /// its types.
  @override
  ChoiceRequest choiceFor(String t, int row, String field) => editor.choiceFor(
    t,
    row,
    t == table.name
        ? AnalyticsBlocks.fieldOfChoice(table.fields, field)
        : field,
  );
}
