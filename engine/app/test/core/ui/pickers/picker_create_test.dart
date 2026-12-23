// Tests «Створити» from a reference field («Ins у вікні вибору створює новий
// елемент і одразу підставляє його»): the card of a new item opens in a dialog
// over the picker, starts from `catalog.new` with the field's context, and the
// saved item goes into the field immediately.
import 'dart:async';

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui/catalog_card.dart';
import 'package:oblik/core/ui/pickers/pickers.dart';
import 'package:oblik/core/ui/typed_ahead.dart'
    show browserTextFieldHasFocus, refKeepsTypedKeys;
import 'package:oblik/features/catalogs/catalog_item_dialog/catalog_item_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _newCpId = '0192f000-0000-7000-8000-0000000000f1';
const _newItemId = '0192f000-0000-7000-8000-0000000000f2';

/// The server of the invoice form plus `catalog.new` / `catalog.save` /
/// `catalog.get`. `catalog.new` answers like the engine: the typed name, the
/// counterparty kind by default; [template] replaces its data.
FakeRpc _rpc({JsonMap? template, JsonMap? templateRepr}) {
  final rpc = standardRpc()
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
          'parent': p['parent'],
          'isGroup': p['isGroup'] ?? false,
          'data':
              template ??
              (p['type'] == 'counterparty'
                  ? {'kind': 'LEGAL'}
                  : <String, Object?>{}),
        },
        'repr':
            templateRepr ??
            (p['type'] == 'counterparty'
                ? {'kind': 'Юридична особа'}
                : <String, Object?>{}),
      },
    )
    ..on('catalog.save', (p) {
      final item = asJsonMap(p['item']);
      return {
        ...item,
        'id':
            item['id'] ?? (p['type'] == 'counterparty' ? _newCpId : _newItemId),
        'type': p['type'],
        'deletionMark': false,
      };
    })
    ..on('catalog.get', (p) {
      final all = [...counterparties, ...items];
      return all.firstWhere((i) => i['id'] == p['id']);
    });
  return rpc;
}

/// Opens the picker of «Контрагент» of the invoice and types [search].
Future<TestApp> _openCounterpartyPicker(
  WidgetTester tester,
  FakeRpc rpc, {
  String search = '',
}) async {
  final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
  // F4: the full picker (a click opens the list under the field).
  await app.documentForm.field('counterparty').openPicker();
  final picker = app.screen.picker;
  expect(picker.title, 'Вибір: Контрагенти');
  if (search.isNotEmpty) {
    await picker.searchField.search(
      search,
      debounce: const Duration(milliseconds: 300),
    );
  }
  return app;
}

JsonMap _sentHeader(FakeRpc rpc) =>
    asJsonMap(asJsonMap(rpc.lastParams('doc.recalculate')['doc'])['header']);

void main() {
  // An empty catalog of the organization offers to create the first item, not
  // to check the form fields.
  testWidgets('an empty catalog under the organization only: «Створіть '
      'перший: «Створити» (Ins)»', (tester) async {
    final rpc = _rpc()
      ..on(
        'catalog.list',
        (p) => {
          'items': const <JsonMap>[],
          'total': 0,
          'applied': [
            {
              'param': r'$org',
              'label': 'Організація',
              'value': 'ТОВ «Приклад Трейд»',
              'strict': true,
            },
          ],
        },
      );
    final app = await _openCounterpartyPicker(tester, rpc);
    final picker = app.screen.picker;
    expect(
      picker,
      showsTextContaining(
        'Немає елементів довідника «Контрагенти» організації '
        '«ТОВ «Приклад Трейд»». Створіть перший: «Створити» (Ins).',
      ),
    );
    expect(picker, hidesTextContaining('перевірте їх'));
  });

  testWidgets('Ins → the card with the typed name → Ctrl+Enter → the field '
      'has the new counterparty', (tester) async {
    final rpc = _rpc();
    final app = await _openCounterpartyPicker(
      tester,
      rpc,
      search: 'Нова Фірма',
    );
    final screen = app.screen;
    final picker = screen.picker;
    expect(picker.createButton, isShown);

    await picker.create();
    final card = screen.card;
    expect(card, isShown);
    // `catalog.new` got the name and the field's context.
    final sent = rpc.lastParams('catalog.new');
    expect(sent['type'], 'counterparty');
    expect(sent['name'], 'Нова Фірма');
    expect(sent['org'], orgId);
    final choice = asJsonMap(sent['choice']);
    expect(choice['form'], 'document:trade.sales_invoice');
    expect(choice['field'], 'counterparty');
    expect(card.form.field('name').text, 'Нова Фірма');

    await card.form.field('edrpou').enterText('41000007');
    await card.form.saveAndClose();

    // The card and the picker are gone, the field shows the new item.
    expect(card, isNotShown);
    expect(screen, hidesText('Вибір: Контрагенти'));
    final saved = asJsonMap(rpc.lastParams('catalog.save')['item']);
    expect(saved['name'], 'Нова Фірма');
    expect(asJsonMap(saved['data'])['edrpou'], '41000007');
    expect(screen, showsText('Нова Фірма'));
    expect(app.documentForm.field('counterparty').text, 'Нова Фірма');
    expect(_sentHeader(rpc)['counterparty'], _newCpId);
    expect(_sentHeader(rpc)[r'counterparty$'], 'Нова Фірма');
  });

  // The card appears after `catalog.new` answers, and what is typed right after
  // Ins must go into «Назва», not into the search of the picker under it (no
  // typed letter is lost; it goes where it was meant to). A browser draws a
  // frame between two keys of a fast typist, and the server may answer while
  // they are typed: the card's route takes the focus, then its form, then
  // «Назва». [openAt] is the letter before which `catalog.new` answers (`null`:
  // after all of them).
  for (final (search, typed, name, frames, openAt) in [
    ('Нова', ' Фірма', 'Нова Фірма', false, null),
    ('', 'Бета', 'Бета', false, null),
    ('', 'Тест', 'Тест', true, null),
    ('', 'Тест', 'Тест', true, 0),
    ('', 'Тест', 'Тест', true, 2),
  ]) {
    testWidgets('Ins and «$typed» ${frames ? 'a frame a key' : 'at once'}, '
        'the server answers ${openAt == null ? 'after them' : 'before letter $openAt'}, '
        'the search «$search»: the card has «$name» in «Назва», the search '
        'keeps its text', (tester) async {
      if (frames) {
        // On the web the browser's text input becomes the card's only some
        // frames after its field has taken the focus; until then it types
        // nothing for a key.
        refKeepsTypedKeys = true;
        final hasFocus = browserTextFieldHasFocus;
        browserTextFieldHasFocus = () => false;
        addTearDown(() {
          refKeepsTypedKeys = kIsWeb;
          browserTextFieldHasFocus = hasFocus;
        });
      }
      final gate = Completer<void>();
      final rpc = _rpc();
      final answer = rpc.handlerOf('catalog.new')!;
      rpc.on('catalog.new', (p) async {
        await gate.future;
        return answer(p);
      });
      final app = await _openCounterpartyPicker(tester, rpc, search: search);
      final screen = app.screen;
      final picker = screen.picker;
      HarnessSettle.framesOnly();
      if (frames) {
        await picker.keys.send(LogicalKeyboardKey.insert);
        await tester.pump(const Duration(milliseconds: 16));
        final letters = typed.split('');
        for (var i = 0; i < letters.length; i++) {
          if (i == openAt) gate.complete();
          await picker.keys.typeKeys(letters[i], settle: false);
          await tester.pump(const Duration(milliseconds: 16));
        }
      } else {
        await picker.keys.keyThenType(LogicalKeyboardKey.insert, typed);
      }
      if (!gate.isCompleted) gate.complete();
      HarnessSettle.reset();
      await screen.settle();

      final card = screen.card;
      expect(card, isShown);
      expect(card.form.field('name').text, name);
      expect(card.form.field('name').hasFocus, isTrue);
      expect(picker.searchText, search);
    });
  }

  testWidgets('an empty filtered list offers «Створити»; the card is '
      'prefilled from catalog.new', (tester) async {
    final rpc = _rpc(
      template: {'kind': 'FOP', 'edrpou': '3000000281'},
      templateRepr: {'kind': 'ФОП'},
    );
    final app = await _openCounterpartyPicker(
      tester,
      rpc,
      search: 'Немає такого',
    );
    final button = app.screen.picker.createInEmptyButton;
    expect(button, isShown);

    await button.tap();
    final card = app.screen.card;
    expect(card, isShown);
    expect(card.form.field('name').text, 'Немає такого');
    expect(card.form.field('edrpou').text, '3000000281');
    expect(card, showsText('ФОП'));

    await card.form.saveAndClose();
    expect(card, isNotShown);
    expect(_sentHeader(rpc)['counterparty'], _newCpId);
  });

  testWidgets('Esc in the card returns to the picker with the focus in the '
      'search field; unsaved changes are asked about', (tester) async {
    final rpc = _rpc();
    final app = await _openCounterpartyPicker(tester, rpc, search: 'Нова');
    final screen = app.screen;
    final picker = screen.picker;
    await picker.create();
    expect(screen.card, isShown);

    // The name typed in the search is the user's data: Esc asks first.
    await screen.keys.escape();
    await screen.unsavedDialog(prefix: 'catalog-leave').discard();
    expect(screen.card, isNotShown);
    expect(picker.title, 'Вибір: Контрагенти');
    expect(
      picker.searchField.hasFocus,
      isTrue,
      reason: 'the keyboard is back in the search field',
    );
    // The typed text is not selected: the next key continues it.
    expect(
      picker.searchField.selection,
      const TextSelection.collapsed(offset: 4),
    );
    expect(rpc.count('catalog.save'), 0);

    // With a change: the card asks; «Закрити без запису» goes back too.
    await picker.create();
    await screen.card.form.field('edrpou').enterText('4100');
    await screen.keys.escape();
    final leave = screen.unsavedDialog(prefix: 'catalog-leave');
    expect(leave, isShown);
    await leave.discard();
    expect(screen.card, isNotShown);
    expect(picker.title, 'Вибір: Контрагенти');
    expect(picker.searchField.hasFocus, isTrue);
    expect(rpc.count('catalog.save'), 0);

    // Esc in the picker: the field keeps its value.
    await screen.keys.escape();
    expect(screen, showsText('ТОВ «Альфа»'));
    expect(app.documentForm.field('counterparty').text, 'ТОВ «Альфа»');
  });

  testWidgets('a page change closes the whole stack: the picker and the card '
      'over it', (tester) async {
    final rpc = _rpc();
    final app = await _openCounterpartyPicker(tester, rpc, search: 'Нова');
    final screen = app.screen;
    await screen.picker.create();
    expect(screen.card, isShown);

    // The card with the typed name asks first, and then the whole stack closes.
    app.router.go('/catalogs/counterparty');
    await tester.pumpAndSettle();
    await screen.unsavedDialog(prefix: 'catalog-leave').discard();
    await tester.pumpAndSettle();
    expect(screen.dialogCount, 0);
    expect(screen.card, isNotShown);
    expect(screen, hidesText('Вибір: Контрагенти'));
  });

  testWidgets('a nested stack picker → card → picker → card closes on a page '
      'change', (tester) async {
    final rpc = _rpc();
    // A contract card has a counterparty field: its picker can create too.
    final contract = <String, Object?>{
      'code': 'contract',
      'label': 'Договір',
      'labelPlural': 'Договори',
      'quick': ['code', 'name'],
      'orgScoped': true,
      'fields': [
        {
          'name': 'counterparty',
          'label': 'Контрагент',
          'kind': 'REF',
          'refType': 'counterparty',
        },
      ],
    };
    rpc.onValue('meta.catalogTypes', [...catalogTypes, contract]);
    final app = await pumpApp(tester, rpc, location: '/');
    final screen = app.screen;
    final context = screen.first(WidgetHarness.ofType<Scaffold>()).element;
    final result = <CatalogItem?>[];
    final open = ProviderScope.containerOf(context)
        .read(catalogCardOpenerProvider)!;
    // ignore: unawaited_futures
    pickCatalogItem(context, type: 'contract', org: orgId).then(result.add);
    await tester.pumpAndSettle();
    expect(open, isNotNull);
    await screen.keys.insertRow();
    final contractCard = screen.cardOf('contract');
    expect(contractCard, isShown);
    // The quick card leaves out the optional field; «Усі реквізити» shows it.
    await contractCard.toggleAllFields();
    await contractCard.form.field('counterparty').openPicker();
    expect(screen.picker.title, 'Вибір: Контрагенти');
    await screen.keys.insertRowByPair();
    expect(screen.cardOf('counterparty'), isShown);

    app.router.go('/catalogs/counterparty');
    await tester.pumpAndSettle();
    expect(screen.dialogCount, 0);
    expect(result, [null]);
  });

  testWidgets('in a goods row: F4 → Ins → the card → Ctrl+Enter → the cell '
      'has the new item', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = app.documentForm.table('goods');
    expect(goods.cell(0, 'Номенклатура').text, 'Стілець офісний');
    await goods.select(0, 'Номенклатура');
    await goods.openPicker();
    final picker = app.screen.picker;
    expect(picker.title, 'Вибір: Номенклатура');

    await picker.create();
    final card = app.screen.card;
    expect(card, isShown);
    final choice = asJsonMap(rpc.lastParams('catalog.new')['choice']);
    expect(choice['table'], 'goods');
    expect(choice['field'], 'item');
    expect(asJsonMap(choice['row'])['item'], itemChairId);

    await card.form.field('name').enterText('Шафа для документів');
    await card.form.saveAndClose();
    expect(card, isNotShown);
    expect(goods.cell(0, 'Номенклатура').text, 'Шафа для документів');
    expect(app.documentForm, showsText('Шафа для документів'));
    final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
    final row = asJsonMap(asJsonList(asJsonMap(sent['tables'])['goods'])[0]);
    expect(row['item'], _newItemId);
  });

  testWidgets('Ctrl+Shift+F4 opens the chosen item; a new name shows in the '
      'field', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final field = app.documentForm.field('counterparty');
    expect(field, isShown);
    await field.openItem();
    final card = app.screen.card;
    expect(card, isShown);
    expect(rpc.lastParams('catalog.get')['id'], alphaId);
    expect(rpc.count('catalog.new'), 0);

    await card.form.field('name').enterText('ТОВ «Альфа-Плюс»');
    await card.form.saveAndClose();
    expect(card, isNotShown);
    expect(app.screen, showsText('ТОВ «Альфа-Плюс»'));
    expect(field.text, 'ТОВ «Альфа-Плюс»');
    // A new name of the same counterparty does not change the saved document,
    // so there is nothing to recalculate and no « *».
    expect(rpc.count('doc.recalculate'), 0);
    expect(app.documentForm.isDirty, isFalse);
    expect(field.hasFocus, isTrue);
  });

  // An empty list is not a Tab stop, so the first Tab from the search goes to
  // «Створити».
  testWidgets('in an empty list one Tab from the search reaches «Створити»', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await _openCounterpartyPicker(
      tester,
      rpc,
      search: 'Немає такого',
    );
    final picker = app.screen.picker;
    final button = picker.createInEmptyButton;
    expect(button, isShown);
    expect(picker.searchField.hasFocus, isTrue);

    await picker.keys.tab();
    expect(button.hasFocus, isTrue);
    await picker.keys.enter();
    expect(app.screen.card, isShown);
  });

  // The chosen item opens with Ctrl+Shift+F4 and, for the
  // mouse, with a button of the field.
  testWidgets('«Відкрити» of a filled reference field opens the item', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final field = app.documentForm.field('counterparty');
    expect(field, showsTooltip('Відкрити (Ctrl+Shift+F4)'));
    await field.openButton.tap();
    expect(app.screen.card, isShown);
    expect(rpc.lastParams('catalog.get')['id'], alphaId);
    expect(app.screen, hidesText('Вибір: Контрагенти'));

    // Cleared, the field has nothing to open.
    await app.screen.keys.escape();
    expect(app.screen.card, isNotShown);
    await field.clearButton.tap();
    expect(field, hidesTooltip('Відкрити (Ctrl+Shift+F4)'));
    expect(field.openButton, isNotShown);
  });

  testWidgets('no «Створити» for a non-creatable catalog or for documents', (
    tester,
  ) async {
    await initializeDateFormatting('uk_UA');
    tester.view.physicalSize = const Size(1600, 1000);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final rpc = _rpc()
      ..onValue('meta.catalogTypes', [
        for (final t in catalogTypes)
          t['code'] == 'organization' ? {...t, 'creatable': false} : t,
      ])
      ..onValue('doc.list', page(const []));
    late BuildContext ctx;
    Widget app(List<Override> overrides) => ProviderScope(
      overrides: [
        rpcProvider.overrideWithValue(rpc),
        keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore()),
        ...overrides,
      ],
      child: MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) {
              ctx = context;
              return const SizedBox();
            },
          ),
        ),
      ),
    );
    await tester.pumpWidget(
      app([catalogCardOpenerProvider.overrideWithValue(openCatalogCard)]),
    );
    final screen = ScreenHarness(tester);

    // ignore: unawaited_futures
    pickCatalogItem(ctx, type: 'organization');
    await tester.pumpAndSettle();
    expect(screen.picker.title, 'Вибір: Організації');
    expect(screen.picker.createButton, isNotShown);
    await screen.keys.insertRow();
    expect(screen.card, isNotShown);
    await screen.keys.escape();

    // ignore: unawaited_futures
    pickCatalogItem(ctx, type: 'counterparty');
    await tester.pumpAndSettle();
    expect(screen.picker.createButton, isShown);
    await screen.keys.escape();

    // ignore: unawaited_futures
    pickReference(ctx, refType: 'trade.sales_invoice');
    await tester.pumpAndSettle();
    expect(screen.picker.title, 'Вибір: Реалізації товарів і послуг');
    expect(screen.picker.createButton, isNotShown);
    await screen.keys.escape();
  });

  testWidgets('a picker without the card of features/catalogs does not '
      'offer «Створити»', (tester) async {
    tester.view.physicalSize = const Size(1600, 1000);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    late BuildContext ctx;
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          rpcProvider.overrideWithValue(_rpc()),
          keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore()),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (context) {
                ctx = context;
                return const SizedBox();
              },
            ),
          ),
        ),
      ),
    );
    // ignore: unawaited_futures
    pickCatalogItem(ctx, type: 'counterparty');
    await tester.pumpAndSettle();
    final picker = ScreenHarness(tester).picker;
    expect(picker.title, 'Вибір: Контрагенти');
    expect(picker.createButton, isNotShown);
  });

  testWidgets(
    'F2 in the picker opens the card of the row under the cursor: what is saved there stays in the list, the cursor on the row, Enter chooses it',
    (tester) async {
      final rpc = _rpc();
      final app = await _openCounterpartyPicker(tester, rpc);
      final screen = app.screen;
      final picker = screen.picker;
      expect(picker.footerText, contains('F2 — змінити'));
      await picker.keys.edit();
      final card = screen.card;
      expect(card, isShown);
      expect(rpc.lastParams('catalog.get')['id'], alphaId);
      expect(card.form.field('name').text, 'ТОВ «Альфа»');
      final lists = rpc.count('catalog.list');
      await card.form.saveAndClose();
      expect(card, isNotShown);
      // The picker stays open and is read again.
      expect(picker.title, 'Вибір: Контрагенти');
      expect(rpc.count('catalog.list'), greaterThan(lists));
      expect(asJsonMap(rpc.lastParams('catalog.save')['item'])['id'], alphaId);
      await picker.chooseSelected();
      expect(screen, hidesText('Вибір: Контрагенти'));
      expect(app.documentForm.field('counterparty').text, 'ТОВ «Альфа»');
    },
  );

  // The server reports in `catalog.list` whether the user may create. Without
  // the right, «Створити» stays, disabled with the reason; Ins shows the reason
  // under the list and nothing opens.
  testWidgets('without the right to create: «Створити» is disabled with the '
      'reason of the server, Ins tells it', (tester) async {
    const refusal =
        'Немає права «Створення» для довідника «Контрагенти». Зверніться до '
        'адміністратора бази.';
    final rpc = _rpc();
    final list = rpc.handlerOf('catalog.list')!;
    rpc.on('catalog.list', (p) async {
      final page = asJsonMap(await list(p));
      if (p['type'] != 'counterparty') return page;
      return {
        ...page,
        'availableActions': [
          {'id': 'create', 'enabled': false, 'reason': refusal},
        ],
      };
    });
    final app = await _openCounterpartyPicker(tester, rpc);
    final picker = app.screen.picker;
    expect(picker.createButton, isShown);
    expect(picker.createButton.isEnabled, isFalse);
    expect(picker.createButton.tooltip, refusal);

    await picker.create();
    expect(picker.footerText, refusal);
    expect(app.screen.card, isNotShown);
    expect(rpc.count('catalog.new'), 0);
  });
  // A value of a kind the user may not view is still shown and chosen, but its
  // card does not open, either from the field (Ctrl+Shift+F4) or from the
  // choice list (F2); the server's reason is given.
  testWidgets('without the right to view the items (`refAccess` of the '
      'form): F2 tells the reason under the list and opens no card', (
    tester,
  ) async {
    const refusal =
        'Немає права «Перегляд» для довідника «Контрагенти». Зверніться до '
        'адміністратора бази.';
    final rpc = _rpc();
    final get = rpc.handlerOf('doc.get')!;
    rpc.on(
      'doc.get',
      (p) async => {
        ...asJsonMap(await get(p)),
        'refAccess': [
          {
            'refType': 'counterparty',
            'open': false,
            'create': false,
            'reason': refusal,
          },
        ],
      },
    );
    final app = await _openCounterpartyPicker(tester, rpc);
    final picker = app.screen.picker;
    final before = rpc.count('catalog.get');
    await picker.keys.edit();
    expect(picker.footerText, refusal);
    expect(app.screen.card, isNotShown);
    expect(rpc.count('catalog.get'), before);
    // the list still chooses
    await picker.chooseSelected();
    expect(app.screen, hidesText('Вибір: Контрагенти'));
  });
}
