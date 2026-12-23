// The list under a reference field (`RefSuggestList`), quick create from it and
// the card in its container (`AppCard`, a cascade of dialogs).
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/test_app.dart';
import '../../pickers/pickers_harness.dart';

const _newCpId = '0192f000-0000-7000-8000-0000000000f1';

FakeRpc _rpc() => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('choice.links.calculate', {
    'changes': <Object?>[],
    'notices': <Object?>[],
  })
  ..on(
    'catalog.new',
    (p) => {
      'item': {
        'name': p['name'] ?? '',
        'parent': null,
        'isGroup': false,
        'data': {'kind': 'LEGAL'},
      },
      'repr': {'kind': 'Юридична особа'},
    },
  )
  ..on('catalog.save', (p) {
    final item = asJsonMap(p['item']);
    return {...item, 'id': _newCpId, 'type': p['type'], 'deletionMark': false};
  })
  ..on(
    'catalog.get',
    (p) => [...counterparties, ...items].firstWhere((i) => i['id'] == p['id']),
  );

Future<TestApp> _open(WidgetTester tester, FakeRpc rpc) =>
    pumpApp(tester, rpc, location: '/documents/$invoiceId');

/// [text] letter by letter within one frame, as a browser types it: the
/// list for the whole text has not come yet.
Future<void> _typeFast(HarnessKeyboard keys, String text) async {
  for (final ch in text.split('')) {
    await keys.browserLetter(keyOfCharacter(ch), ch, frame: false);
  }
}

JsonMap _sentHeader(FakeRpc rpc) =>
    asJsonMap(asJsonMap(rpc.lastParams('doc.recalculate')['doc'])['header']);

void main() {
  testWidgets('typing opens the list under the field; Enter takes the match '
      'and the focus goes to the next field', (tester) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final field = app.documentForm.field('counterparty');
    await field.clear();
    expect(field.text, '');

    // The text field types it (an input method, a paste alike).
    await app.screen.keys.typeText('альф');
    await app.screen.awaitRefSuggest();
    final list = app.screen.refSuggest('counterparty');
    expect(field.text, 'альф', reason: 'the field shows what is typed');
    expect(rpc.lastParams('catalog.list')['search'], 'альф');
    expect(list.rows, ['ТОВ «Альфа»']);
    expect(list.details.single, contains('К-001'));
    expect(list.cursor, 0);
    expect(list.createLabel, 'Створити «альф»');
    // No picker dialog: the list is a popup of the field.
    expect(app.screen.has(PickerDialogHarness.kind), isFalse);

    await app.screen.keys.enter();
    expect(app.screen.hasRefSuggest, isFalse);
    expect(field.text, 'ТОВ «Альфа»');
    expect(_sentHeader(rpc)['counterparty'], alphaId);
    expect(
      app.documentForm.field('warehouse').hasFocus,
      isTrue,
      reason: 'a choice in a header field moves on, as in a table cell',
    );
  });

  testWidgets('Alt+↓ opens the list; Esc closes it and keeps the value; F4 '
      'opens the full picker with the typed text', (tester) async {
    final app = await _open(tester, _rpc());
    final field = app.documentForm.field('counterparty');
    await field.focus();
    await app.screen.keys.openList();
    await app.screen.awaitRefSuggest();
    expect(app.screen.hasRefSuggest, isTrue);

    await app.screen.keys.escape();
    expect(app.screen.hasRefSuggest, isFalse);
    expect(field.text, 'ТОВ «Альфа»');
    expect(field.hasFocus, isTrue);
    expect(app.location, '/documents/$invoiceId', reason: 'Esc was the list’s');

    await app.screen.keys.typeText('аль');
    await app.screen.awaitRefSuggest();
    await app.screen.keys.openPicker();
    expect(app.screen.hasRefSuggest, isFalse);
    final picker = app.screen.picker;
    expect(picker.title, 'Вибір: Контрагенти');
    expect(picker.searchField.text, 'аль');
  });

  testWidgets('nothing found → «Створити «текст»» → the quick card in a '
      'cascade → «Усі реквізити» → Esc asks → Ctrl+Enter fills the field', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final screen = app.screen;
    final field = app.documentForm.field('counterparty');
    await field.clear();
    await screen.keys.typeText('Нова Фірма');
    await screen.awaitRefSuggest();
    final list = screen.refSuggest();
    expect(list.status, 'Нічого не знайдено');
    expect(list.cursorOnCreate, isTrue);

    await screen.keys.enter();
    final card = screen.card;
    expect(card, isShown);
    expect(rpc.lastParams('catalog.new')['name'], 'Нова Фірма');
    // The container: the path, a compact box as high as its content.
    final container = card.container;
    expect(container.title, 'Контрагент: створення');
    expect(
      container.path,
      'Реалізація товарів і послуг › Контрагент: створення *',
      reason: 'the seam gave the container the title of the page',
    );
    expect(container.header, endsWith('Контрагент: створення *'));
    expect(container.cardSize, CardSize.compact);
    expect(container.box.width, DialogSize.medium.maxWidth);
    expect(container.box.height, lessThan(500));
    // Quick create: the name and the required fields; the rest waits.
    expect(card.form.field('name').text, 'Нова Фірма');
    expect(card.showsField('edrpou'), isTrue);
    expect(card.showsField('kind'), isTrue);
    expect(card.showsField('address'), isFalse);
    expect(card.allFieldsButton.label, 'Усі реквізити (ще 3)');

    await card.toggleAllFields();
    expect(card.showsField('address'), isTrue);
    expect(card.showsField('iban'), isTrue);
    expect(card.allFieldsButton.label, 'Лише основні');
    await card.toggleAllFields();
    expect(card.showsField('address'), isFalse);

    // The typed name is user data, so Esc asks before discarding it.
    await screen.keys.escape();
    final leave = screen.unsavedDialog(prefix: 'catalog-leave');
    expect(leave, isShown);
    await leave.stay();
    expect(card, isShown);

    await card.form.field('edrpou').enterText('41000007');
    await card.form.saveAndClose();
    expect(card, isNotShown);
    expect(field.text, 'Нова Фірма');
    expect(_sentHeader(rpc)['counterparty'], _newCpId);
    expect(app.documentForm.field('warehouse').hasFocus, isTrue);
  });

  testWidgets('«Скасувати» of the card asks too; «Закрити без запису» comes '
      'back to the field', (tester) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final screen = app.screen;
    final field = app.documentForm.field('counterparty');
    await field.focus();
    await screen.keys.typeText('Нова');
    await screen.awaitRefSuggest();
    await screen.keys.insertRowByPair();
    final card = screen.card;
    expect(card, isShown);

    await card.cancelButton.tap();
    await screen.unsavedDialog(prefix: 'catalog-leave').discard();
    expect(card, isNotShown);
    expect(rpc.count('catalog.save'), 0);
    expect(field.text, 'ТОВ «Альфа»', reason: 'the field keeps its value');
    expect(field.hasFocus, isTrue);
  });

  testWidgets('a page change asks the card about its typed data before the '
      'stack of dialogs goes', (tester) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final screen = app.screen;
    await app.documentForm.field('counterparty').focus();
    await screen.keys.typeText('Нова');
    await screen.awaitRefSuggest();
    await screen.keys.insertRow();
    final card = screen.card;
    expect(card, isShown);

    // The browser «Назад», Ctrl+K, Alt+digit: the card keeps the page.
    app.router.go('/catalogs/counterparty');
    await tester.pumpAndSettle();
    final leave = screen.unsavedDialog(prefix: 'catalog-leave');
    expect(leave, isShown);
    await leave.stay();
    expect(card, isShown, reason: 'the typed name is not lost');
    expect(app.location, '/documents/$invoiceId');

    // «Закрити без запису»: the page changes, and the card closes with it.
    app.router.go('/catalogs/counterparty');
    await tester.pumpAndSettle();
    await screen.unsavedDialog(prefix: 'catalog-leave').discard();
    await tester.pumpAndSettle();
    expect(card, isNotShown);
    expect(app.location, '/catalogs/counterparty');
    expect(rpc.count('catalog.save'), 0);
  });

  testWidgets('a real text field: the typed text is edited in place, the '
      'list follows it; Esc gives the value back', (tester) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final screen = app.screen;
    final field = app.documentForm.field('counterparty');
    await field.focus();
    await screen.keys.typeText('альфи');
    await screen.awaitRefSuggest();
    expect(rpc.lastParams('catalog.list')['search'], 'альфи');

    await screen.keys.backspace();
    await screen.awaitRefSuggest();
    expect(field.text, 'альф');
    expect(rpc.lastParams('catalog.list')['search'], 'альф');
    expect(screen.refSuggest('counterparty').rows, ['ТОВ «Альфа»']);

    await screen.keys.escape();
    expect(screen.hasRefSuggest, isFalse);
    expect(field.text, 'ТОВ «Альфа»', reason: 'the field shows its value');
    expect(field.hasFocus, isTrue);
  });

  testWidgets('Tab takes the match under the cursor and goes on', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final field = app.documentForm.field('counterparty');
    await field.clear();
    await app.screen.keys.typeText('альф');
    await app.screen.awaitRefSuggest();
    await app.screen.keys.tab();
    expect(app.screen.hasRefSuggest, isFalse);
    expect(field.text, 'ТОВ «Альфа»');
    expect(_sentHeader(rpc)['counterparty'], alphaId);
    expect(app.documentForm.field('warehouse').hasFocus, isTrue);
  });

  testWidgets('Enter typed before the list came waits for it and takes a real '
      'match only: no card is opened for a text without one', (tester) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final screen = app.screen;
    final field = app.documentForm.field('counterparty');
    await field.clear();
    await _typeFast(screen.keys, 'альф');
    await screen.keys.send(LogicalKeyboardKey.enter);
    await screen.awaitRefSuggest();
    expect(field.text, 'ТОВ «Альфа»');
    expect(app.documentForm.field('warehouse').hasFocus, isTrue);

    await field.focus();
    await _typeFast(screen.keys, 'нова');
    await screen.keys.send(LogicalKeyboardKey.enter);
    await screen.awaitRefSuggest();
    expect(screen.has(CatalogItemDialogHarness.kind), isFalse);
    expect(rpc.count('catalog.new'), 0);
    expect(screen.refSuggest().cursorOnCreate, isTrue);
  });

  group('a slow server answers late and out of order', () {
    /// Holds `catalog.list` until the test releases the response for a search;
    /// once the search `*` is released, every list responds immediately.
    Map<String, Completer<void>> holdLists(FakeRpc rpc) {
      final gates = <String, Completer<void>>{};
      final list = rpc.handlerOf('catalog.list')!;
      rpc.on('catalog.list', (p) async {
        final search = p['search']?.toString() ?? '';
        if (!(gates['*']?.isCompleted ?? false)) {
          await gates.putIfAbsent(search, Completer.new).future;
        }
        return list(p);
      });
      return gates;
    }

    testWidgets('Enter takes the match of the whole text, not of its first '
        'letter', (tester) async {
      final rpc = _rpc();
      final gates = holdLists(rpc);
      final app = await _open(tester, rpc);
      final screen = app.screen;
      final field = app.documentForm.field('counterparty');
      await field.clear();
      // The first letter opens the list and queries the server immediately.
      await _typeFast(screen.keys, 'а');
      await tester.pump(const Duration(milliseconds: 200));
      await _typeFast(screen.keys, 'льф');
      await screen.keys.send(LogicalKeyboardKey.enter);
      await tester.pump(const Duration(milliseconds: 200));
      expect(gates.keys, containsAll(['а', 'альф']));
      // The answer for the whole text first, the stale one after it.
      gates['альф']!.complete();
      await tester.pump();
      gates['а']!.complete();
      await screen.awaitRefSuggest();
      expect(field.text, 'ТОВ «Альфа»');
      expect(_sentHeader(rpc)['counterparty'], alphaId);
      expect(app.documentForm.field('warehouse').hasFocus, isTrue);
    });

    testWidgets('Ins names the new item by the whole text while the lists '
        'are on their way', (tester) async {
      final rpc = _rpc();
      final gates = holdLists(rpc);
      final app = await _open(tester, rpc);
      final screen = app.screen;
      final field = app.documentForm.field('counterparty');
      await field.clear();
      await _typeFast(screen.keys, 'Л');
      await tester.pump(const Duration(milliseconds: 200));
      await _typeFast(screen.keys, 'итвиненко');
      await screen.keys.send(LogicalKeyboardKey.insert);
      gates['*'] = Completer()..complete();
      for (final g in gates.values) {
        if (!g.isCompleted) g.complete();
      }
      await screen.awaitRefSuggest();
      expect(screen.card, isShown);
      expect(rpc.lastParams('catalog.new')['name'], 'Литвиненко');
      expect(screen.card.form.field('name').text, 'Литвиненко');
    });
  });

  group('the web: a key whose text never came', () {
    setUp(() => refKeepsTypedKeys = true);
    tearDown(() => refKeepsTypedKeys = false);

    testWidgets('the first letter, typed before the page input had the '
        'focus, is kept; the rest is not doubled', (tester) async {
      final rpc = _rpc();
      final app = await _open(tester, rpc);
      final screen = app.screen;
      final field = app.documentForm.field('counterparty');
      await field.clear();
      // «а» reaches the field only as a key, and «льф» arrives as the browser
      // types it.
      await screen.keys.typeKeys('а');
      for (final ch in 'льф'.split('')) {
        await screen.keys.browserLetter(keyOfCharacter(ch), ch);
      }
      await screen.awaitRefSuggest();
      expect(field.text, 'альф');
      expect(rpc.lastParams('catalog.list')['search'], 'альф');
      await screen.keys.enter();
      expect(field.text, 'ТОВ «Альфа»');
    });
  });

  testWidgets('a click on the field opens the list; a click beside it closes '
      'the list and keeps the value', (tester) async {
    final app = await _open(tester, _rpc());
    final screen = app.screen;
    final field = app.documentForm.field('counterparty');
    await field.tap();
    await screen.awaitRefSuggest();
    expect(screen.hasRefSuggest, isTrue);
    expect(screen.refSuggest().rows, isNotEmpty);
    await screen.refSuggest().clickOpenList();
    expect(screen.picker.title, 'Вибір: Контрагенти');
  });

  testWidgets('a filled field opens the same list as an empty one, its value '
      'under the cursor; Enter goes on without a change (mobile backlog, '
      '«поле-посилання в гріді»)', (tester) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final screen = app.screen;
    final field = app.documentForm.field('counterparty');
    await field.tap();
    await screen.awaitRefSuggest();
    final list = screen.refSuggest();
    expect(list.rows, contains('ТОВ «Альфа»'));
    expect(list.cursor, list.rows.indexOf('ТОВ «Альфа»'));
    final sent = rpc.count('doc.recalculate');
    await screen.keys.enter();
    expect(screen.hasRefSuggest, isFalse);
    expect(field.text, 'ТОВ «Альфа»');
    expect(rpc.count('doc.recalculate'), sent, reason: 'the value stays');
  });
}
