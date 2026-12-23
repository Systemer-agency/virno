// «Імпорт вхідних ПН і РК (XML)» is available where the accountant looks for
// it, not only as a button on the «ПДВ» page: the processor in «Усе в розділі»
// and Ctrl+K opens `/vat?tab=registry&action=importIncoming`, which runs the
// import immediately, and the journals of incoming tax invoices and adjustments
// have the same command (`documentJournal` of the `vat` module).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/vat/medoc_dialogs/medoc_dialogs.dart';

import '../../../harness_core/harness.dart';
import '../../../support/test_app.dart';
import 'vat_page_harness.dart';
import 'vat_page_test.dart' show vatRpc;

/// A file picker that counts its calls; the accountant closes it without
/// choosing files.
final class _Picker {
  int calls = 0;

  Future<List<ImportPick>> call() async {
    calls++;
    return const [];
  }
}

void main() {
  testWidgets('the route with action=importIncoming opens the registry and '
      'the choice of the files once', (tester) async {
    final picker = _Picker();
    final app = await pumpApp(
      tester,
      vatRpc(),
      location: '/vat?tab=registry&action=importIncoming',
      overrides: [incomingFilesPickerProvider.overrideWithValue(picker.call)],
    );
    expect(app.harness(VatPageHarness.kind).registry.exists, isTrue);
    expect(picker.calls, 1);
    // Rebuilding the page does not open the picker again.
    await tester.pumpAndSettle();
    expect(picker.calls, 1);
  });

  testWidgets('the page without an action does not open the choice', (
    tester,
  ) async {
    final picker = _Picker();
    await pumpApp(
      tester,
      vatRpc(),
      location: '/vat?tab=registry',
      overrides: [incomingFilesPickerProvider.overrideWithValue(picker.call)],
    );
    expect(picker.calls, 0);
  });

  for (final type in [
    'vat.incoming_tax_invoice',
    'vat.incoming_tax_adjustment',
  ]) {
    testWidgets('the journal of $type has the import, it opens the choice', (
      tester,
    ) async {
      final picker = _Picker();
      final app = await pumpApp(
        tester,
        vatRpc(),
        location: '/documents?type=$type',
        overrides: [incomingFilesPickerProvider.overrideWithValue(picker.call)],
      );
      final import = app.journal.action('importIncoming');
      expect(import.label, contains('Імпорт вхідних ПН і РК (XML)'));
      await import.tap();
      expect(app.location, contains('action=importIncoming'));
      expect(picker.calls, 1);
    });
  }

  testWidgets('the journal of another type has no import', (tester) async {
    final app = await pumpApp(
      tester,
      vatRpc(),
      location: '/documents?type=trade.sales_invoice',
    );
    expect(app.journal.action('importIncoming').exists, isFalse);
  });
}
