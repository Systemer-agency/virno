import 'package:material_ui/material_ui.dart';

import '../../../json.dart';
import '../../../models/meta.dart';
import '../../actions/app_commands.dart';
import '../../app_dialog/app_dialog.dart';
import '../../ds/ds.dart';
import '../../fields/field_editor/field_editor.dart';

/// The editor of one cell of a matrix (Enter / F2 in [MatrixGrid]): every field
/// of the cell (the value and its details) for each row of the cell. A cell
/// that may hold several rows (`MatrixShape.multiple`) adds (Ins) and removes
/// them. [errors] holds the messages of a failed save for each row of the cell
/// by field; each appears under its field. Pops the rows of the cell (the
/// values of [fields]), or `null` when cancelled.
Future<List<JsonMap>?> showMatrixCellDialog(
  BuildContext context, {
  required String title,
  required List<FieldMeta> fields,
  required List<JsonMap> entries,
  List<Map<String, String>> errors = const [],
  bool multiple = false,
  bool readOnly = false,
  String? org,
}) => showAppDialog<List<JsonMap>>(
  context,
  builder: (_) => MatrixCellDialog(
    title: title,
    fields: fields,
    entries: entries,
    errors: errors,
    multiple: multiple,
    readOnly: readOnly,
    org: org,
  ),
);

class MatrixCellDialog extends StatefulWidget {
  const MatrixCellDialog({
    super.key,
    required this.title,
    required this.fields,
    required this.entries,
    this.errors = const [],
    this.multiple = false,
    this.readOnly = false,
    this.org,
  });

  /// «Іваненко І. І.: 03.11.2026».
  final String title;

  /// The fields of the cell: the value first, then the details.
  final List<FieldMeta> fields;

  /// The rows of the cell as they are now.
  final List<JsonMap> entries;

  /// The messages for the rows of [entries], by field (in the same order).
  final List<Map<String, String>> errors;
  final bool multiple;
  final bool readOnly;
  final String? org;

  @override
  State<MatrixCellDialog> createState() => _MatrixCellDialogState();
}

class _Line {
  _Line(JsonMap values, [this.errors = const {}]) : values = {...values};

  final JsonMap values;

  /// The server's messages by field; they stay with their row of the cell when
  /// another row is added or removed.
  final Map<String, String> errors;
}

class _MatrixCellDialogState extends State<MatrixCellDialog> {
  late final List<_Line> _lines = [
    for (final (i, e) in widget.entries.indexed)
      _Line(e, i < widget.errors.length ? widget.errors[i] : const {}),
    // A single-value cell gets a line to edit even when it is empty.
    if (widget.entries.isEmpty && !widget.multiple) _Line(const {}),
  ];
  String? _error;

  FieldMeta get _value => widget.fields.first;

  void _add() {
    if (widget.readOnly || !widget.multiple) return;
    setState(() => _lines.add(_Line(const {})));
  }

  void _remove(int i) => setState(() => _lines.removeAt(i));

  void _submit() {
    final out = <JsonMap>[];
    for (final l in _lines) {
      final v = l.values[_value.name];
      if (v == null || '$v'.isEmpty) continue;
      if (widget.multiple && out.any((e) => '${e[_value.name]}' == '$v')) {
        setState(() => _error = '«${_value.label}» «$v» уже є в цій клітинці');
        return;
      }
      out.add(l.values);
    }
    Navigator.of(context).pop(out);
  }

  @override
  Widget build(BuildContext context) {
    final readOnly = widget.readOnly;
    return AppDialog(
      key: const Key('matrix-cell-dialog'),
      title: widget.title,
      primary: readOnly
          ? null
          : DialogPrimary.button(
              key: const Key('matrix-cell-ok'),
              onPressed: _submit,
              label: KeyLabel(
                AppCommands.withKey(context, 'Готово', AppCommands.submit),
              ),
            ),
      dismiss: readOnly ? DialogDismiss.close : DialogDismiss.cancel,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (_lines.isEmpty)
            Padding(
              padding: const EdgeInsets.only(bottom: DsSpace.md),
              child: Text('Клітинка порожня.', style: DsText.muted(context)),
            ),
          // Ins adds a row of the cell, Del on a row removes it after a
          // question (DsFieldRows).
          DsFieldRows(
            rowCount: _lines.length,
            rowKey: (i) => _lines[i],
            expandCells: true,
            cells: (_, i) => [
              for (final (n, f) in widget.fields.indexed)
                Expanded(
                  child: FieldEditor(
                    key: ValueKey('matrix-cell-$i-${f.name}'),
                    meta: f,
                    value: _lines[i].values[f.name],
                    repr: _lines[i].values[f.reprKey]?.toString(),
                    errorText: _lines[i].errors[f.name],
                    org: widget.org,
                    readOnly: readOnly,
                    autofocus: i == 0 && n == 0,
                    onChanged: (v, repr, {required commit}) => setState(() {
                      _lines[i].values[f.name] = v;
                      if (repr != null) _lines[i].values[f.reprKey] = repr;
                      _error = null;
                    }),
                  ),
                ),
            ],
            onRemove: readOnly || !widget.multiple ? null : _remove,
            onAdd: readOnly || !widget.multiple ? null : _add,
            addKey: const Key('matrix-cell-add'),
            addLabel: 'Додати',
          ),
          if (_error case final e?)
            NoticeBanner(tone: StatusTone.error, text: e),
        ],
      ),
    );
  }
}
