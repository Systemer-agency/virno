import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets(
    'list shows attributes from metadata, search and deleted toggle',
    (tester) async {
      final rpc = standardRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/catalogs/counterparty',
      );
      final list = app.catalogList;
      final screen = app.screen;
      expect(screen, showsText('ТОВ «Альфа»'));
      expect(screen, showsText('30000001'));
      expect(screen, showsText('Юридична особа')); // enum label, not raw value
      expect(screen, hidesText('ТОВ «Бета»')); // marked for deletion
      expect(rpc.lastParams('catalog.list'), {
        'type': 'counterparty',
        'limit': 100,
        'offset': 0,
      });

      expect(list.deletedFilter, showsText('Позначені на вилучення'));
      await list.toggleDeleted();
      expect(rpc.lastParams('catalog.list')['includeDeleted'], isTrue);
      expect(screen, showsText('ТОВ «Бета»'));
      final beta = list.table.rowWithText('ТОВ «Бета»').cell('Назва');
      expect(beta.textStyle?.decoration, TextDecoration.lineThrough);

      await list.search('альфа');
      expect(rpc.lastParams('catalog.list')['search'], 'альфа');
      expect(screen, hidesText('ТОВ «Бета»'));
    },
  );

  testWidgets(
    'Ins creates an item; form validates and saves through catalog.save',
    (tester) async {
      final rpc = standardRpc();
      rpc.on('catalog.save', (p) {
        final item = asJsonMap(p['item']);
        return {
          ...item,
          'id': '0192f000-0000-7000-8000-0000000000a9',
          'deletionMark': false,
        };
      });
      rpc.on(
        'catalog.get',
        (p) => {
          'id': p['id'],
          'code': 'К-003',
          'name': 'ТОВ «Гамма»',
          'isGroup': false,
          'deletionMark': false,
          'data': {'edrpou': '30000003', 'kind': 'LEGAL'},
        },
      );
      final app = await pumpApp(
        tester,
        rpc,
        location: '/catalogs/counterparty',
      );
      await app.screen.keys.insertRow();
      expect(app.location, '/catalogs/counterparty/new');
      final card = app.catalogItem;
      expect(card.title, 'Контрагент: створення');
      expect(app.screen, showsText('Контрагент: створення'));

      // Saving an empty form is stopped on the client with per-field messages.
      await card.saveFromMenu();
      expect(app.screen, showsText('Не заповнено поле «Назва»'));
      expect(app.screen, showsText('Не заповнено поле «ЄДРПОУ / РНОКПП»'));
      expect(rpc.count('catalog.save'), 0);

      final name = card.field('name');
      expect(name.label, 'Назва *');
      await name.enterText('ТОВ «Гамма»');
      final edrpou = card.field('edrpou');
      expect(edrpou.label, 'ЄДРПОУ / РНОКПП *');
      await edrpou.enterText('30000003');
      final kind = card.field('kind');
      expect(kind.label, 'Вид *');
      await kind.choose('Юридична особа');
      final vatPayer = card.field('vatPayer');
      expect(vatPayer.checkbox.label, 'Платник ПДВ');
      await vatPayer.toggle();

      await card.saveFromMenu();
      final item = asJsonMap(rpc.lastParams('catalog.save')['item']);
      expect(rpc.lastParams('catalog.save')['type'], 'counterparty');
      expect(item['name'], 'ТОВ «Гамма»');
      expect(item.containsKey('id'), isFalse);
      expect(item['data'], {
        'edrpou': '30000003',
        'kind': 'LEGAL',
        'vatPayer': true,
      });
      expect(
        app.location,
        '/catalogs/counterparty/0192f000-0000-7000-8000-0000000000a9',
      );
    },
  );

  testWidgets('server validation messages are shown on fields', (tester) async {
    final rpc = standardRpc()
      ..onValue('catalog.get', counterparties.first)
      ..onError(
        'catalog.save',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилка перевірки даних',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'data.edrpou', 'message': 'ЄДРПОУ має містити 8 цифр'},
            ],
          },
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs/counterparty/$alphaId',
    );
    final card = app.catalogItem;
    expect(app.screen, showsText('Контрагент: ТОВ «Альфа»'));
    final edrpou = card.field('edrpou');
    expect(edrpou.label, 'ЄДРПОУ / РНОКПП *');
    await edrpou.enterText('123');
    await card.save();
    expect(
      asJsonMap(
        asJsonMap(rpc.lastParams('catalog.save')['item'])['data'],
      )['edrpou'],
      '123',
    );
    expect(app.screen, showsText('Помилка перевірки даних'));
    // Shown both in the banner and under the field.
    expect(app.screen, showsText('ЄДРПОУ має містити 8 цифр'));
    expect(app.screen, showsText('• ЄДРПОУ має містити 8 цифр'));
    expect(edrpou.errorText, 'ЄДРПОУ має містити 8 цифр');
  });

  // F9 must work in a catalog list.
  testWidgets('F9 copies the current item into a new card; saving creates a '
      'new item with the copied data', (tester) async {
    final rpc = standardRpc()
      ..on('catalog.get', (p) => counterparties.first)
      ..on(
        'catalog.save',
        (p) => {
          ...asJsonMap(p['item']),
          'id': '0192f000-0000-7000-8000-0000000000a9',
          'deletionMark': false,
        },
      );
    final app = await pumpApp(tester, rpc, location: '/catalogs/counterparty');
    await app.screen.keys.copyRow();
    expect(app.location, '/catalogs/counterparty/new?copyOf=$alphaId');
    final card = app.catalogItem;
    expect(card.title, 'Контрагент: створення');
    expect(card.field('name').text, 'ТОВ «Альфа»');
    expect(card.field('edrpou').text, '30000001');

    await card.saveFromMenu();
    final item = asJsonMap(rpc.lastParams('catalog.save')['item']);
    expect(item.containsKey('id'), isFalse);
    expect(item['name'], 'ТОВ «Альфа»');
    expect(asJsonMap(item['data'])['edrpou'], '30000001');
  });

  // The server decides what the list may do (`availableActions` of
  // `catalog.list`). Without the right, «Створити», «Скопіювати» (the client's
  // create with the values of a row) and «Позначити на вилучення» stay,
  // disabled with its reason, and the keys report it.
  testWidgets('without the rights the commands of the list are disabled '
      'with the reason of the server; Ins, F9 and Del tell it', (tester) async {
    const noCreate =
        'Немає права «Створення» для довідника «Контрагенти». Зверніться до '
        'адміністратора бази.';
    const noMark =
        'Немає права «Позначення на вилучення» для довідника «Контрагенти».';
    final rpc = standardRpc();
    final list = rpc.handlerOf('catalog.list')!;
    rpc.on('catalog.list', (p) async {
      final page = asJsonMap(await list(p));
      if (p['type'] != 'counterparty') return page;
      return {
        ...page,
        'availableActions': [
          {'id': 'create', 'enabled': false, 'reason': noCreate},
          {'id': 'edit', 'enabled': true},
          {'id': 'markDeletion', 'enabled': false, 'reason': noMark},
        ],
      };
    });
    final app = await pumpApp(tester, rpc, location: '/catalogs/counterparty');
    final catalogs = app.catalogList;
    expect(catalogs.createButton.isEnabled, isFalse);
    expect(catalogs.createButton.tooltip, noCreate);
    expect(catalogs.action('copy').tooltip, noCreate);
    final menu = await catalogs.more.open();
    expect(menu.canRun('markDeletion'), isFalse);
    expect(menu.reasonOf('markDeletion'), noMark);
    await app.screen.keys.escape();

    await catalogs.create();
    expect(app.screen.snack.message, noCreate);
    await app.screen.keys.copyRow();
    expect(app.location, '/catalogs/counterparty');
    await catalogs.table.deleteSelected();
    expect(app.screen.snack.message, noMark);
    expect(rpc.count('catalog.markDeleted'), 0);
  });

  testWidgets('Del toggles the deletion mark after confirmation', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..on(
        'catalog.markDeleted',
        (p) => {...counterparties.first, 'deletionMark': p['mark']},
      );
    final app = await pumpApp(tester, rpc, location: '/catalogs/counterparty');
    final confirm = await app.catalogList.markSelected();
    expect(confirm, showsText('Позначити на вилучення?'));
    expect(
      confirm,
      showsText('«ТОВ «Альфа»»: Позначити елемент на вилучення?'),
    );
    expect(confirm.confirmButton.label, 'Позначити на вилучення');
    await confirm.confirm();
    expect(rpc.lastParams('catalog.markDeleted'), {
      'type': 'counterparty',
      'id': alphaId,
      'mark': true,
    });
  });

  testWidgets('hierarchical catalogs navigate into groups', (tester) async {
    final rpc = standardRpc();
    const groupId = '0192f000-0000-7000-8000-0000000000f1';
    rpc.on('catalog.list', (p) {
      if (p['parent'] == groupId) return page([items.first]);
      return page([
        {
          'id': groupId,
          'code': 'Г-01',
          'name': 'Меблі',
          'isGroup': true,
          'parent': null,
          'deletionMark': false,
          'data': <String, Object?>{},
        },
        items[1],
      ]);
    });
    final app = await pumpApp(tester, rpc, location: '/catalogs/item');
    final screen = app.screen;
    expect(screen, showsText('Меблі'));
    expect(
      screen,
      showsText('2\u{00a0}500,0000'),
    ); // price formatted with scale 4
    await screen.keys.enter();
    expect(rpc.lastParams('catalog.list')['parent'], groupId);
    expect(screen, showsText('Стілець офісний'));
    await screen.keys.backspace();
    expect(rpc.lastParams('catalog.list').containsKey('parent'), isFalse);
  });

  testWidgets('reference picker selects a catalog item with the keyboard', (
    tester,
  ) async {
    // Contract catalog with a counterparty reference field.
    final rpc = standardRpc()
      ..onValue('meta.catalogTypes', [
        ...catalogTypes,
        {
          'code': 'contract',
          'label': 'Договір',
          'labelPlural': 'Договори',
          'fields': [
            {
              'name': 'counterparty',
              'label': 'Контрагент',
              'kind': 'REF',
              'refType': 'counterparty',
              'required': true,
            },
            {'name': 'paymentDays', 'label': 'Відстрочка, днів', 'kind': 'INT'},
          ],
        },
      ])
      ..on('catalog.save', (p) => {...asJsonMap(p['item']), 'id': 'k1'})
      ..onValue('catalog.get', {
        'id': 'k1',
        'code': '',
        'name': 'Договір 5',
        'data': <String, Object?>{},
      });
    final app = await pumpApp(tester, rpc, location: '/catalogs/contract/new');
    final card = app.catalogItem;
    final name = card.field('name');
    expect(name.label, 'Назва *');
    await name.enterText('Договір 5');
    await card.field('counterparty').chooseButton.tap();
    final picker = app.screen.picker;
    expect(picker, showsText('Вибір: Контрагенти'));
    expect(picker.searchField.label, 'Пошук');
    await picker.search('альфа');
    await picker.chooseSelected();
    expect(card.field('counterparty').text, 'ТОВ «Альфа»');
    expect(app.screen, showsText('ТОВ «Альфа»'));
    final days = card.field('paymentDays');
    expect(days.label, 'Відстрочка, днів');
    await days.enterText('15');
    await card.saveAndCloseButton.tap();
    final data = asJsonMap(
      asJsonMap(rpc.lastParams('catalog.save')['item'])['data'],
    );
    expect(data['counterparty'], alphaId);
    expect(data[r'counterparty$'], 'ТОВ «Альфа»');
    expect(data['paymentDays'], 15);
  });
}
