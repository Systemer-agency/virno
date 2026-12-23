// Ctrl+S keeps the keyboard where it was. The first save of a new document
// gives it its own address (`/documents/new/<type>` → `/documents/<id>`), and
// the form there is a new page, where the focus would be on no field
// (`FLUTTER-VIEW` in the browser). The same field, «Коментар» or the same cell
// gets it back; a saved document keeps it as it was.
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..onValue('doc.new', invoiceJson(id: null))
  ..onValue('doc.get', invoiceJson())
  ..on('doc.recalculate', (p) => recalcInvoice(asJsonMap(p['doc'])))
  ..on('doc.save', (p) {
    final doc = recalcInvoice(asJsonMap(p['doc']));
    return {
      ...doc,
      'id': invoiceId,
      'number': 'РН-000100',
      'version': ((doc['version'] as int?) ?? 0) + 1,
      'status': 'DRAFT',
    };
  })
  ..on(
    'catalog.get',
    (p) => counterparties.firstWhere((c) => c['id'] == p['id']),
  );

Future<TestApp> _openNew(WidgetTester tester) =>
    pumpApp(tester, _rpc(), location: '/documents/new/trade.sales_invoice');

void main() {
  testWidgets('a new document: after Ctrl+S at its own address the same '
      'header field has the keyboard', (tester) async {
    final app = await _openNew(tester);
    await app.documentForm.field('counterparty').focus();
    await app.documentForm.save();
    expect(app.location, AppRoutes.document(invoiceId));
    expect(app.documentForm.field('counterparty').hasFocus, isTrue);
  });

  testWidgets('a new document: «Коментар» keeps the keyboard after Ctrl+S', (
    tester,
  ) async {
    final app = await _openNew(tester);
    await app.documentForm.comment.focus();
    await app.documentForm.save();
    expect(app.location, AppRoutes.document(invoiceId));
    expect(app.documentForm.comment.hasFocus, isTrue);
  });

  testWidgets('a new document: the cell under the cursor keeps it', (
    tester,
  ) async {
    final app = await _openNew(tester);
    final goods = app.documentForm.table('goods');
    await goods.select(0, 'Кількість');
    final cell = goods.currentCell;
    await app.documentForm.save();
    expect(app.location, AppRoutes.document(invoiceId));
    final after = app.documentForm.table('goods');
    expect(after.hasFocus, isTrue);
    expect(after.currentCell, cell);
  });

  // A cell that is not being edited must not take ⌘S for a typed «s», which
  // would begin the edit and never save the form.
  testWidgets(
    'on a Mac ⌘S from a cell of a table part saves; the cell keeps the '
    'keyboard and no edit begins',
    (tester) async {
      final app = await _openNew(tester);
      final goods = app.documentForm.table('goods');
      await goods.select(0, 'Кількість');
      final cell = goods.currentCell;
      await app.documentForm.save();
      expect(app.location, AppRoutes.document(invoiceId));
      final after = app.documentForm.table('goods');
      expect(after.isEditing, isFalse);
      expect(after.currentCell, cell);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  testWidgets('a saved document: Ctrl+S keeps the keyboard in its field', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: AppRoutes.document(invoiceId),
    );
    await app.documentForm.field('counterparty').focus();
    await app.documentForm.save();
    expect(app.documentForm.field('counterparty').hasFocus, isTrue);
  });
}
