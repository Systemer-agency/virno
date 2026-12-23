import 'package:material_ui/material_ui.dart';

import '../../../../core/json.dart';
import '../../../../core/models/models.dart';
import '../../../../core/ui/form_dialog/form_dialog.dart';

/// Opens the editor of one row of a catalog table (a change of the military
/// records, a tenure period) and returns the row, or `null`. It shows the
/// fields of [table] with `showFormDialog`, «Готово» (Ctrl+Enter); the required
/// fields are checked before the row is returned.
Future<JsonMap?> showCatalogRowDialog(
  BuildContext context, {
  required String title,
  required TableMeta table,
  required JsonMap row,
  String? org,
}) => showFormDialog<JsonMap>(
  context,
  id: 'hr-row-${table.name}',
  title: title,
  fields: table.fields,
  initial: deepCopyMap(row),
  saveLabel: 'Готово',
  size: DialogSize.large,
  org: org,
  save: (values) async => {...values},
);
