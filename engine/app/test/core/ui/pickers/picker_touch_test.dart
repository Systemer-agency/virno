// Tests the picker used by touch: on a phone it is a page; the key legend is
// hidden, the labels name no keys, and «Змінити» (the keyboard's F2) is a
// button. One touch of a row (of the table on a tablet, of a card on a phone)
// chooses it.
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null);

const _gammaId = '0192f000-0000-7000-8000-0000000000e7';

/// [_rpc] whose list of counterparties has a second one to choose,
/// ТОВ «Гамма».
FakeRpc _rpcWithGamma() {
  final rpc = _rpc();
  final base = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) {
    if (p['type'] != 'counterparty') return base(p);
    return page([
      counterparties.first,
      {
        'id': _gammaId,
        'code': 'К-003',
        'name': 'ТОВ «Гамма»',
        'isGroup': false,
        'parent': null,
        'deletionMark': false,
        'data': {'edrpou': '30000003', 'kind': 'LEGAL', 'vatPayer': true},
      },
    ]);
  });
  return rpc;
}

void main() {
  testWidgets('a phone: the picker is a page; a finger gets the buttons '
      'without the keys', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/documents/$invoiceId',
      window: WindowSize.phone,
    );
    await app.documentForm.field('counterparty').openPicker();
    final picker = app.screen.picker;
    expect(picker.isPage, isTrue);
    // The mouse: the legend of the keys, «Створити (Ins)», no «Змінити».
    expect(picker.footerText, contains('Enter — обрати'));
    expect(picker.createButton.label, endsWith('(Ins)'));
    expect(picker.editButton, isNotShown);

    await picker.searchField.touch();
    expect(picker.hasFooter, isFalse);
    expect(picker.createButton.label, isNot(contains('(Ins)')));
    expect(picker.editButton, isShown);
    expect(picker.chooseButton, isShown);
  });

  for (final (name, window, cards) in [
    ('a tablet: a row of the table', WindowSize.tablet, false),
    ('a phone: a card', WindowSize.phone, true),
  ]) {
    testWidgets('$name — one touch chooses it and closes the picker', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        _rpcWithGamma(),
        location: '/documents/$invoiceId',
        window: window,
      );
      final field = app.documentForm.field('counterparty');
      expect(field.text, 'ТОВ «Альфа»');
      await field.openPicker();
      final picker = app.screen.picker;
      expect(picker.table.showsCards, cards);
      await picker.table.rowWithText('ТОВ «Гамма»').touch();
      expect(picker, isNotShown);
      expect(field.text, 'ТОВ «Гамма»');
    });
  }
}
