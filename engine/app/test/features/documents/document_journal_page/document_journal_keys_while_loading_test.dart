// Tests the keys pressed while a journal of documents opens (as the page of a
// section): Ins pressed before the rows arrive must not be lost («Ins не
// виконано»). The journal is a page of a section, so it gets the keys once its
// rows are there: Ins opens a new document, and the date typed after it goes
// into the date.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../document_form_page/document_header_harness.dart';

const _journal = '/documents?type=trade.sales_invoice';
const _new = '/documents/new/trade.sales_invoice';

/// The rows of the journal arrive when [gate] opens; `doc.new` and the desktop
/// (its unposted documents) respond immediately.
FakeRpc _rpc(Completer<void> gate) => standardRpc()
  ..onValue('ui.prefs.set', {'values': <String, Object?>{}})
  ..on('doc.list', (p) async {
    if (p['status'] == null) await gate.future;
    return page([invoiceJson()]);
  })
  ..onValue('doc.new', invoiceJson(id: null));

void main() {
  testWidgets('Ins and a date while the journal loads: the new document '
      'opens once the journal is there, with that date', (tester) async {
    final gate = Completer<void>();
    final app = await pumpApp(tester, _rpc(gate));
    HarnessSettle.framesOnly();
    app.router.go(_journal);
    await app.screen.settle();
    await app.screen.keys.send(LogicalKeyboardKey.insert);
    await app.screen.keys.typeKeys('15112026');
    expect(app.location, _journal);
    gate.complete();
    HarnessSettle.reset();
    await app.screen.settle();
    expect(app.location, _new);
    final form = app.documentForm;
    expect(form.dateInput.hasFocus, isTrue);
    expect(form.dateInput.text, '15112026');
    expect(app.screen, hidesTextContaining('не виконано'));
  });
}
