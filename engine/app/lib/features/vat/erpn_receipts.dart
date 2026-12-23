import 'package:material_ui/material_ui.dart';

import '../../core/ui/error_view/error_view.dart';
import 'erpn_dialogs/erpn_dialogs.dart';
import 'vat_api.dart';

/// Loads the ЄРПН receipts of a tax invoice or adjustment
/// (`vat.erpnReceipt.list`) and shows them; a failure is reported in a snack.
Future<void> showErpnReceipts(
  BuildContext context, {
  required VatApi api,
  required String docId,
  required String title,
}) async {
  try {
    final receipts = await api.history(docId);
    if (!context.mounted) return;
    await showErpnHistoryDialog(context, title: title, receipts: receipts);
  } on Object catch (e) {
    if (context.mounted) showErrorSnack(context, e);
  }
}
