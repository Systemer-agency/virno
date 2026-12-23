// Tests Ctrl+S / Ctrl+Enter in a document form reached by an address or the
// browser history.
//
// Such a change builds the journal below the form in one go. The journal loads
// after the form, and if the autofocus of its table took the focus into that
// hidden page, the form's shortcuts would never get the keys. The form keeps
// the keyboard the way the catalog card does (`_keepFocus`).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/documents/document_form_page/document_form_page.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

// Desktop and web: a click outside a text field takes its focus away.
final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('doc.list', page([invoiceJson()]))
  ..onValue('doc.get', invoiceJson())
  ..on('doc.save', (p) {
    final doc = recalcInvoice(asJsonMap(p['doc']));
    return {
      ...doc,
      'version': ((doc['version'] as int?) ?? 0) + 1,
      'status': p['post'] == true ? 'POSTED' : 'DRAFT',
    };
  });

/// What the browser does on a typed address or «Назад» / «Вперед».
Future<void> _browserGoesTo(WidgetTester tester, String location) async {
  final message = const JSONMethodCodec().encodeMethodCall(
    MethodCall('pushRouteInformation', {'location': location, 'state': null}),
  );
  await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
    'flutter/navigation',
    message,
    (_) {},
  );
  await tester.pumpAndSettle();
}

final _form = AppRoutes.document(invoiceId);

void main() {
  testWidgets('by address from a catalog: Ctrl+S, then Ctrl+Enter', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/catalogs/counterparty');
    await _browserGoesTo(tester, _form);
    final form = app.harness(DocumentFormHarness.kind);
    expect(form, isShown);
    expect(app.screen.focusInside<DocumentFormPage>(), isTrue);

    await form.save();
    expect(rpc.count('doc.save'), 1);
    expect(rpc.lastParams('doc.save')['post'], isFalse);

    // Ctrl+Enter posts and closes the form.
    await form.post();
    expect(rpc.count('doc.save'), 2);
    expect(rpc.lastParams('doc.save')['post'], isTrue);
    expect(form, isNotShown);
    expect(app.location, isNot(_form));
  }, variant: _desktop);

  testWidgets('a click on the form keeps its shortcuts', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/catalogs/counterparty');
    await _browserGoesTo(tester, _form);
    final form = app.harness(DocumentFormHarness.kind);
    // A click on the number line outside any field.
    expect(form.subtitleText.value, 'РН-000012 від 15.03.2026');
    await form.subtitleText.tap();
    expect(app.screen.focusInside<DocumentFormPage>(), isTrue);
    await form.save();
    expect(rpc.count('doc.save'), 1);
  }, variant: _desktop);

  testWidgets('by the browser history (Back, then Forward): Ctrl+S', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: _form);
    final form = app.harness(DocumentFormHarness.kind);
    await _browserGoesTo(tester, '/catalogs/counterparty');
    expect(form, isNotShown);
    await _browserGoesTo(tester, _form);
    expect(form, isShown);
    expect(app.screen.focusInside<DocumentFormPage>(), isTrue);

    await form.save();
    expect(rpc.count('doc.save'), 1);
  }, variant: _desktop);

  testWidgets('the journal below the form gets the focus back on «←»', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/catalogs/counterparty',
    );
    await _browserGoesTo(tester, _form);
    final form = app.harness(DocumentFormHarness.kind);
    expect(form.backButton.tooltip, 'Назад (Esc)');
    await form.backButton.tap();
    expect(app.location, startsWith(AppRoutes.documents));
    expect(form, isNotShown);
    // The journal keeps the keyboard: ↓ and Enter open a document.
    expect(app.screen.hasPrimaryFocus, isTrue);
    expect(app.screen.focusInside<DocumentFormPage>(), isFalse);
    expect(app.screen.focusIsOnScope, isFalse);
  }, variant: _desktop);
}
