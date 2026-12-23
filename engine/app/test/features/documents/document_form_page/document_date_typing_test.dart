import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'document_header_harness.dart';

/// A saved invoice dated 15.03.2026 in a database locked up to 30.11.2025: the
/// target date 22.12.2025 is open, and 22.12.2020 is locked.
FakeRpc _rpc() => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..onValue('period.lock.get', {'org': orgId, 'lockDate': '2025-11-30'})
  ..on('doc.save', (p) {
    final doc = recalcInvoice(asJsonMap(p['doc']));
    return {...doc, 'version': ((doc['version'] as int?) ?? 0) + 1};
  });

void _expectEditable(DocumentFormHarness form, String typed) {
  expect(form.lockedPeriodNote, isNotShown, reason: 'locked after «$typed»');
  expect(form.dateInput.isReadOnly, isFalse);
}

String _savedDate(FakeRpc rpc) =>
    asJsonMap(rpc.lastParams('doc.save')['doc'])['date'].toString();

void main() {
  // `22.12.20` must not become 22.12.2020 while it is being typed, or the form
  // locks mid-typing and the last two digits are lost.
  for (final typed in ['22.12.2025', '22122025']) {
    testWidgets('typing $typed under a period lock keeps every digit', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
      final form = app.documentForm;
      _expectEditable(form, '');
      for (var i = 1; i <= typed.length; i++) {
        final prefix = typed.substring(0, i);
        await form.dateInput.enterText(prefix);
        _expectEditable(form, prefix);
        expect(app.screen, showsText(prefix));
      }
      await form.dateInput.commit();
      _expectEditable(form, typed);
      expect(form.dateInput.text, '22.12.2025');

      await form.save();
      expect(rpc.count('doc.save'), 1);
      expect(_savedDate(rpc), '2025-12-22');
    });
  }

  testWidgets('Ctrl+S right after a short date saves that date', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    await form.dateInput.enterText('221225');
    await form.save();
    expect(rpc.count('doc.save'), 1);
    expect(_savedDate(rpc), '2025-12-22');
    expect(form.dateInput.text, '22.12.2025');
  });

  testWidgets('a committed date of the locked period cannot be saved: the '
      'server says why, the date stays editable', (tester) async {
    const reason =
        'Період закрито: дата документа 22.12.2020 не пізніше дати заборони '
        'змін 30.11.2025';
    // `doc.recalculate` answers the edited document with its commands: a
    // date in the closed period cannot be written (backend actions.rs).
    final rpc = _rpc()
      ..on('doc.recalculate', (p) {
        final doc = recalcInvoice(asJsonMap(p['doc']));
        final locked = doc['date'].toString().compareTo('2025-11-30') <= 0;
        return {
          ...doc,
          'availableActions': [
            for (final id in ['edit', 'post'])
              {'id': id, 'enabled': !locked, 'reason': locked ? reason : null},
          ],
        };
      });
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    await form.dateInput.enterText('22.12.20');
    _expectEditable(form, '22.12.20');
    await form.dateInput.commit();
    // «Провести ▾» and «Записати» of its menu: unavailable, the reason in
    // the tooltip, the menu closed
    expect(form.mainButton.isEnabled, isFalse);
    expect(form.mainButton.tooltip, reason);
    expect(form.mainButton.canOpenMenu, isFalse);
    // The stored document is open: the date can be corrected.
    _expectEditable(form, '22.12.2020');
    await form.save();
    expect(rpc.count('doc.save'), 0);
  });
}
