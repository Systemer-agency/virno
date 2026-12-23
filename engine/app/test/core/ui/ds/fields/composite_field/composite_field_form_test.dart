// Tests the composite field in a real form, the counterparty card, against a
// fake server that describes «Адреса» as the contract says (`kind: COMPOSITE`,
// `parts`) and writes the value as the server would, giving the parts their
// `presentation`. The field takes the whole row; `catalog.save` receives the
// value as an object of the parts.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show Size;
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../../../harness_core/harness.dart';
import '../../../../../support/fake_rpc.dart';
import '../../../../../support/fixtures.dart';
import '../../../../../support/fixtures_composite.dart';
import '../../../../../support/test_app.dart';

Future<TestApp> _open(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('counterparty'),
  );
  unawaited(app.router.push(AppRoutes.catalogItem('counterparty', alphaId)));
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app;
}

void main() {
  testWidgets('an old line of text: shown as it is; filled in parts and '
      'saved — the server gets the parts and shows its presentation', (
    tester,
  ) async {
    final rpc = compositeRpc(address: oldAddressLine);
    final app = await _open(tester, rpc);
    final card = app.catalogItem;
    final address = card.field('address');
    expect(address.fieldKind.name, 'composite');
    expect(address.text, oldAddressLine);

    final composite = address.first(DsCompositeFieldHarness.kind);
    await composite.openParts();
    final dialog = composite.partsDialog;
    expect(dialog, showsTextContaining('«$oldAddressLine»'));
    await dialog.form.field('postalCode').enterText('01030');
    await dialog.form.field('locality').enterText('Київ');
    await dialog.form.field('street').enterText('вул. Січових Стрільців');
    await dialog.form.field('building').enterText('10');
    await dialog.form.field('premises').enterText('3');
    await app.screen.keys.submit();
    expect(dialog.exists, isFalse);
    // The card holds the parts: it is changed but not saved.
    expect(rpc.count('catalog.save'), 0);
    expect(address.text, '01030, Київ, вул. Січових Стрільців, 10, 3');

    await card.save();
    expect(rpc.count('catalog.save'), 1);
    final saved = asJsonMap(rpc.lastParams('catalog.save')['item']);
    expect(asJsonMap(saved['data'])['address'], {
      'postalCode': '01030',
      'locality': 'Київ',
      'street': 'вул. Січових Стрільців',
      'building': '10',
      'premises': '3',
    });
    expect(
      card.field('address').text,
      '01030, Київ, вул. Січових Стрільців, 10, 3',
    );
  });

  testWidgets('a written value: its presentation; the dialog has its '
      'parts', (tester) async {
    final app = await _open(tester, compositeRpc(address: writtenAddress));
    final address = app.catalogItem.field('address');
    expect(address.text, writtenAddressText);
    final composite = address.first(DsCompositeFieldHarness.kind);
    await composite.openParts();
    expect(composite.partsDialog.form.field('street').text, 'вул. Хрещатик');
    await app.screen.keys.escape();
    expect(composite.partsDialog.exists, isFalse);
  });

  testWidgets('no address: an empty field', (tester) async {
    final app = await _open(tester, compositeRpc());
    expect(app.catalogItem.field('address').text, '');
  });

  for (final size in const [Size(1280, 700), Size(1920, 1080)]) {
    testWidgets('${size.width.toInt()}×${size.height.toInt()}: the field '
        'takes the whole row of the form', (tester) async {
      final app = await _open(tester, compositeRpc(address: writtenAddress));
      tester.view.physicalSize = size;
      await tester.pumpAndSettle();
      final card = app.catalogItem;
      final address = card.field('address').rect;
      // As wide as the widest field: the whole row of its column.
      for (final f in card.fields) {
        expect(
          address.width,
          greaterThanOrEqualTo(f.rect.width),
          reason: f.name,
        );
      }
      // Nothing sits beside it in its column: a field in the same row is in
      // another column of the form.
      for (final f in card.fields) {
        if (f.name == 'address') continue;
        final r = f.rect;
        final sameRow = r.top < address.bottom && r.bottom > address.top;
        final sameColumn = r.left < address.right && r.right > address.left;
        expect(sameRow && sameColumn, isFalse, reason: '${f.name} $r');
      }
    });
  }
}
