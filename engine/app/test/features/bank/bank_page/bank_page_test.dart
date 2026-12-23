import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/bank/bank_api.dart';
import 'package:oblik/features/bank/bank_page/bank_page.dart';
import 'package:oblik/core/ui/statement_file.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../bank_export_dialog/bank_export_dialog_harness.dart';
import 'bank_page_harness.dart';

const nbsp = ' ';
const currentAccId = '0192f000-0000-7000-8000-000000000ba1';
const seaAccId = '0192f000-0000-7000-8000-000000000ba2';
const receiptId = '0192f000-0000-7000-8000-000000000bd1';
const taxPaymentId = '0192f000-0000-7000-8000-000000000bd2';

final statementBytes = Uint8List.fromList(
  utf8.encode(
    '1CClientBankExchange\r\n'
    'ВерсияФормата=1.03\r\n'
    'Кодировка=Windows\r\n'
    'СекцияДокумент=Платежное поручение\r\n'
    'Сумма=1200.00\r\n'
    'КонецДокумента\r\n'
    'КонецФайла\r\n',
  ),
);

JsonMap _account(String id, String name, String kind) => {
  'id': id,
  'code': id.substring(id.length - 3),
  'name': name,
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'data': {'kind': kind},
};

final bankAccounts = <JsonMap>[
  _account(seaAccId, 'СЕА ПДВ UA02 …0001', 'VAT'),
  _account(currentAccId, 'Поточний UA21 …6001', 'CURRENT'),
];

final parsedLines = <JsonMap>[
  {
    'date': '2026-03-03',
    'amount': '1200.00',
    'direction': 'IN',
    r'counterparty$': 'ТОВ «Альфа»',
    'purpose': 'Оплата за рахунком РФ-000012',
    'match': {
      'kind': 'invoice',
      'docType': 'cash.bank_receipt',
      'confidence': 95,
      'reason': 'Номер рахунку РФ-000012 у призначенні',
    },
  },
  {
    'date': '2026-03-04',
    'amount': '350.50',
    'direction': 'OUT',
    'counterparty': 'ГУ ДПС у м. Києві',
    'purpose': '*;101;12345678;ПДФО за лютий',
    'match': {
      'kind': 'tax',
      'docType': 'cash.bank_payment',
      'confidence': 80,
      'reason': 'Формат призначення «*;101;…»',
    },
  },
  {
    'date': '2026-03-05',
    'amount': '25.00',
    'direction': 'OUT',
    'counterparty': '0192f000-0000-7000-8000-0000000000ff',
    'purpose': 'Переказ за договором 15',
    'match': {
      'kind': 'unknown',
      'docType': null,
      'confidence': 0,
      'reason': 'Контрагента не знайдено',
    },
  },
];

JsonMap _doc(String id, String type, String number, String total) => {
  'id': id,
  'type': type,
  'typeLabel': type == 'cash.bank_receipt'
      ? 'Надходження на банківський рахунок'
      : 'Списання з банківського рахунку',
  'org': orgId,
  'number': number,
  'date': '2026-03-04',
  'status': 'DRAFT',
  'version': 1,
  'header': {r'counterparty$': 'ТОВ «Альфа»'},
  'tables': const <String, Object?>{},
  'totals': {'total': total},
};

FakeRpc bankRpc({List<JsonMap>? accounts}) {
  final rpc = standardRpc()
    ..onValue('meta.documentTypes', [
      ...documentTypes,
      {
        'code': 'cash.bank_receipt',
        'label': 'Надходження на банківський рахунок',
        'labelPlural': 'Надходження на банківський рахунок',
        'module': 'cash',
      },
      {
        'code': 'cash.bank_payment',
        'label': 'Списання з банківського рахунку',
        'labelPlural': 'Списання з банківського рахунку',
        'module': 'cash',
      },
    ])
    ..on('catalog.list', (p) {
      final source = switch (p['type']) {
        'organization' => organizations,
        'bank_account' => accounts ?? bankAccounts,
        _ => <JsonMap>[],
      };
      return page(source);
    })
    // The totals are the server's (`summary.totalIn` / `totalOut`); the client
    // sums nothing.
    ..onValue('cash.bankStatement.preview', {
      'summary': {
        'totalIn': '1200.00',
        'totalOut': '375.50',
        'documents': 3,
        'new': 3,
        'duplicates': 0,
        'recognized': 2,
      },
      'lines': parsedLines,
    })
    ..onValue('cash.bankStatement.import', {
      'created': [receiptId, taxPaymentId],
      'skipped': [
        {'line': 3, 'reason': 'Рядок не розпізнано: створіть документ вручну'},
      ],
    })
    ..on(
      'doc.get',
      (p) => p['id'] == receiptId
          ? _doc(receiptId, 'cash.bank_receipt', 'БН-000001', '1200.00')
          : _doc(taxPaymentId, 'cash.bank_payment', 'БВ-000001', '350.50'),
    );
  return rpc;
}

/// File picker that returns [file] and counts its invocations.
class FakePicker {
  FakePicker(this.file);

  PickedFile? file;
  int calls = 0;

  Future<PickedFile?> call() async {
    calls++;
    return file;
  }
}

/// The bank page of the app with [picker] as the file dialog.
Future<(TestApp, BankPageHarness)> pumpBank(
  WidgetTester tester,
  FakeRpc rpc,
  FakePicker picker,
) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: '/bank',
    overrides: [statementPickerProvider.overrideWithValue(picker.call)],
  );
  return (app, app.harness(BankPageHarness.kind));
}

void main() {
  testWidgets('«Вивантажити платежі…» opens the export with the chosen '
      'account (Б8)', (tester) async {
    final rpc = bankRpc();
    final picker = FakePicker(null);
    final (_, bank) = await pumpBank(tester, rpc, picker);
    await bank.exportButton.tap();
    final dialog = ScreenHarness(tester).first(BankExportDialogHarness.kind);
    expect(dialog.field('bankAccount').text, 'Поточний UA21 …6001');
    expect(dialog.field('format').text, contains('1С — Клієнт банку'));
  });

  testWidgets('before a file «⋮» is not drawn: «Створити документи» comes '
      'with its button, on a phone too', (tester) async {
    final rpc = bankRpc();
    final picker = FakePicker(
      PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
    );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/bank',
      window: WindowSize.phone,
      overrides: [statementPickerProvider.overrideWithValue(picker.call)],
    );
    final bank = app.harness(BankPageHarness.kind);
    expect(bank.moreButton.isShown, isFalse);
    expect(bank.actions.ids, isNot(contains('import')));
    expect(bank.actions.withoutTarget, isEmpty);

    await bank.chooseFileButton.touch();
    expect(bank.importButton.exists, isTrue);
    expect(bank.moreButton.isShown, isFalse);
    expect(bank.actions.withoutTarget, isEmpty);
  });

  testWidgets('before a file Ctrl+Enter says why there is nothing to create '
      'yet, without «⋮» (keyboard.md §1, U23 review)', (tester) async {
    final rpc = bankRpc();
    final (app, bank) = await pumpBank(tester, rpc, FakePicker(null));
    expect(bank.moreButton.isShown, isFalse);

    await bank.importByKeyboard();
    expect(app.screen.snack.message, 'Оберіть файл виписки');
    expect(rpc.count('cash.bankStatement.import'), 0);
  });

  testWidgets('preselects the current account; choosing a file parses it', (
    tester,
  ) async {
    final rpc = bankRpc();
    final picker = FakePicker(
      PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
    );
    final (app, bank) = await pumpBank(tester, rpc, picker);
    expect(bank.account.text, 'Поточний UA21 …6001');
    expect(bank, showsText('Поточний UA21 …6001'));
    expect(rpc.count('cash.bankStatement.preview'), 0);

    await bank.chooseFile();
    expect(picker.calls, 1);
    expect(bank, showsTextContaining('kl_to_1c.txt • '));
    expect(bank.fileName.value, startsWith('kl_to_1c.txt • '));
    final params = rpc.lastParams('cash.bankStatement.preview');
    expect(params['org'], orgId);
    expect(params['bankAccount'], currentAccId);
    expect(params['format'], '1c');
    expect(base64Decode(params['content']! as String), statementBytes);

    // The server's totals 1200.00 in and 375.50 out; 2 of 3 recognized = 67 %.
    expect(
      bank.summary.value,
      'Рядків: 3 • Розпізнано: 2 (67 %) • Надходження: 1${nbsp}200,00 • '
      'Списання: 375,50',
    );
    final preview = bank.preview;
    expect(preview, showsText('Рахунок за номером у призначенні'));
    expect(preview, showsText('Податковий платіж'));
    expect(preview, showsText('Не розпізнано'));
    expect(preview, showsText('Надходження на банківський рахунок'));
    expect(preview, showsText('Списання з банківського рахунку'));
    expect(preview, showsText('95 %'));
    expect(preview, showsText('80 %'));
    expect(preview.cell(1, 'Контрагент').text, 'ГУ ДПС у м. Києві');
    expect(app.screen, showsText('ГУ ДПС у м. Києві'));
    // A bare id is never shown as the counterparty.
    expect(app.screen, hidesTextContaining('0192f000'));
    expect(preview, showsText('Номер рахунку РФ-000012 у призначенні'));
  });

  testWidgets('prefers the hryvnia current account over a currency one and '
      'lists the latest bank documents (З-18)', (tester) async {
    const usdId = '0192f000-0000-7000-8000-0000000000c1';
    const uahCur = '0192f000-0000-7000-8000-0000000000c2';
    const usdCur = '0192f000-0000-7000-8000-0000000000c3';
    final rpc = bankRpc(
      accounts: [
        {
          ..._account(usdId, 'Валютний рахунок USD', 'CURRENT'),
          'data': {'kind': 'CURRENT', 'currency': usdCur},
        },
        {
          ..._account(currentAccId, 'Поточний UA21 …6001', 'CURRENT'),
          'data': {'kind': 'CURRENT', 'currency': uahCur},
        },
      ],
    );
    final list = rpc.handlerOf('catalog.list')!;
    rpc
      ..on('catalog.list', (p) {
        if (p['type'] != 'currency') return list(p);
        return page([
          {'id': usdCur, 'code': 'USD', 'name': 'Долар США'},
          {'id': uahCur, 'code': 'UAH', 'name': 'Гривня'},
        ]);
      })
      ..on(
        'doc.list',
        (p) => page([
          {
            'id': receiptId,
            'type': 'cash.bank_receipt',
            'typeLabel': 'Надходження на банківський рахунок',
            'number': 'БН-000007',
            'date': '2026-03-02',
            'status': 'POSTED',
            'total': '1500.00',
            r'counterparty$': 'ТОВ «Альфа»',
          },
        ]),
      );
    final (app, bank) = await pumpBank(tester, rpc, FakePicker(null));
    expect(bank.account.text, 'Поточний UA21 …6001');
    expect(bank, showsText('Поточний UA21 …6001'));
    expect(app.screen, hidesText('Валютний рахунок USD'));
    final docs = rpc.lastParams('doc.list');
    expect(docs['types'], ['cash.bank_receipt', 'cash.bank_payment']);
    expect(docs['limit'], 10);
    expect(docs['ascending'], false);
    expect(bank, showsText('Останні банківські документи'));
    expect(bank.recentDocuments, showsText('БН-000007'));
    expect(app.screen, showsText('БН-000007'));
  });

  // «Останні документи» lists only the types the user may view (from the
  // server's menu); the server rejects a filter by any other type with 1007, so
  // it is not asked for one.
  testWidgets('the latest bank documents ask only for the types the user may '
      'view', (tester) async {
    final rpc = bankRpc(
      accounts: [_account(currentAccId, 'Поточний UA21 …6001', 'CURRENT')],
    )..onValue('doc.list', page(const []));
    final sections = rpc.handlerOf('meta.sections')!;
    rpc.on('meta.sections', (p) async {
      // A role without the payments from the account.
      final menu = jsonDecode(jsonEncode(await sections(p))) as List;
      for (final s in menu) {
        for (final g in (s as Map)['groups'] as List) {
          ((g as Map)['items'] as List).removeWhere(
            (i) => (i as Map)['code'] == 'cash.bank_payment',
          );
        }
      }
      return menu;
    });
    await pumpBank(tester, rpc, FakePicker(null));
    expect(rpc.lastParams('doc.list')['types'], ['cash.bank_receipt']);
  });

  test('preferredBankAccount: hryvnia current, then any current', () {
    CatalogItem acc(String id, String kind, [String? cur]) => CatalogItem(
      id: id,
      code: id,
      name: id,
      data: {'kind': kind, 'currency': ?cur},
    );
    expect(
      preferredBankAccount([
        acc('vat', 'VAT'),
        acc('usd', 'CURRENT', 'c-usd'),
        acc('uah', 'CURRENT', 'c-uah'),
      ], hryvnia: 'c-uah')?.id,
      'uah',
    );
    expect(
      preferredBankAccount([
        acc('usd', 'CURRENT', 'c-usd'),
        acc('plain', 'CURRENT'),
      ])?.id,
      'plain',
    );
    expect(
      preferredBankAccount([acc('vat', 'VAT'), acc('usd', 'CURRENT', 'x')])?.id,
      'usd',
    );
    expect(preferredBankAccount([acc('vat', 'VAT')]), isNull);
  });

  testWidgets('a file that is not 1CClientBankExchange is refused locally', (
    tester,
  ) async {
    final rpc = bankRpc();
    final picker = FakePicker(
      PickedFile(
        name: 'statement.csv',
        bytes: Uint8List.fromList(utf8.encode('Дата;Сума\n03.03.2026;1200')),
      ),
    );
    final (app, bank) = await pumpBank(tester, rpc, picker);
    await bank.chooseFile();
    expect(bank.fileError, isShown);
    expect(app.screen, showsTextContaining('Це не виписка'));
    expect(bank.fileError.value, contains('Це не виписка'));
    expect(rpc.count('cash.bankStatement.preview'), 0);
    expect(bank.importButton, isNotShown);
  });

  testWidgets('creates drafts (optionally posted) and opens a created '
      'document', (tester) async {
    final rpc = bankRpc();
    final picker = FakePicker(
      PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
    );
    final (app, bank) = await pumpBank(tester, rpc, picker);
    await bank.chooseFile();

    await bank.togglePost();
    await bank.import();
    final params = rpc.lastParams('cash.bankStatement.import');
    expect(params['createDrafts'], isTrue);
    expect(params['post'], isTrue);
    expect(params['bankAccount'], currentAccId);
    expect(base64Decode(params['content']! as String), statementBytes);
    expect(rpc.paramsOf('doc.get'), [
      {'id': receiptId},
      {'id': taxPaymentId},
    ]);
    expect(bank, showsText('Створені документи'));
    expect(bank.created.columnTexts('Внутрішній №'), [
      'БН-000001',
      'БВ-000001',
    ]);
    expect(app.screen, showsText('БН-000001'));
    expect(app.screen, showsText('БВ-000001'));
    expect(
      bank,
      showsText(
        'Пропущено рядок 3: Рядок не розпізнано: створіть документ вручну',
      ),
    );
    expect(
      app.screen,
      showsText('Створено документів: 2, пропущено рядків: 1'),
    );
    expect(
      app.screen.snack.message,
      'Створено документів: 2, пропущено рядків: 1',
    );
    // The same statement cannot be imported twice by accident.
    expect(bank.importButton, isNotShown);
    expect(bank.newStatementButton, isShown);

    await bank.openCreated('БВ-000001');
    expect(app.location, '/documents/$taxPaymentId');
  });

  // A draft opened from the list and posted must not stay «Чернетка» there.
  testWidgets('a created document posted in its form is «Проведено» in the '
      'list, the change of a colleague comes too', (tester) async {
    final rpc = bankRpc();
    final picker = FakePicker(
      PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
    );
    final (app, bank) = await pumpBank(tester, rpc, picker);
    await bank.chooseFile();
    await bank.import();
    final before = rpc.handlerOf('doc.get')!;
    final posted = <String>{};
    rpc.on('doc.get', (p) async {
      final doc = await before(p);
      return posted.contains(p['id'])
          ? {...asJsonMap(doc), 'status': 'POSTED'}
          : doc;
    });
    expect(bank.created.columnTexts('Стан'), ['Чернетка', 'Чернетка']);

    await bank.openCreated('БВ-000001');
    posted.add(taxPaymentId);
    app.router.pop();
    await app.screen.settle();
    expect(bank.created.columnTexts('Стан'), ['Чернетка', 'Проведено']);

    posted.add(receiptId);
    app.feed.push({'entity': 'DOCUMENT', 'id': receiptId, 'action': 'POSTED'});
    await app.screen.settle();
    expect(bank.created.columnTexts('Стан'), ['Проведено', 'Проведено']);
  });

  testWidgets(
    'the import makes no counterparty unless asked; asked, it marks the new ones',
    (tester) async {
      final rpc = bankRpc();
      final picker = FakePicker(
        PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
      );
      final (app, bank) = await pumpBank(tester, rpc, picker);
      await bank.chooseFile();
      // Line 3 has no counterparty the database knows, so the switch is there
      // and off.
      expect(bank.createCounterpartiesFlag, isShown);
      const newCounterparty = '0192f000-0000-7000-8000-0000000000c3';
      // After the import the statement is recognised again: line 3 is in the
      // books now, with the counterparty that the import created.
      final made = <JsonMap>[
        for (final (i, l) in parsedLines.indexed)
          {
            ...l,
            'index': i + 1,
            if (i == 2) ...{
              'counterparty': newCounterparty,
              r'counterparty$': 'ТОВ «Нова»',
              'status': 'duplicate',
            },
          },
      ];
      rpc
        ..on(
          'cash.bankStatement.preview',
          (_) => {
            'lines': rpc.count('cash.bankStatement.import') == 0
                ? parsedLines
                : made,
          },
        )
        // The import answers what it wrote.
        ..onValue('cash.bankStatement.import', {
          'created': [receiptId, taxPaymentId],
          'counterparties': [newCounterparty],
        });
      await bank.toggleCreateCounterparties();
      await bank.import();
      expect(
        rpc.lastParams('cash.bankStatement.import')['createCounterparties'],
        isTrue,
      );
      expect(bank.newCounterparty(3), isShown);
      expect(bank.newCounterparty(1), isNotShown);
      expect(
        app.screen.snack.message,
        'Створено документів: 2, нових контрагентів: 1',
      );
    },
  );

  testWidgets('without the switch the import asks for no counterparty', (
    tester,
  ) async {
    final rpc = bankRpc();
    final picker = FakePicker(
      PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
    );
    final (_, bank) = await pumpBank(tester, rpc, picker);
    await bank.chooseFile();
    await bank.import();
    expect(
      rpc.lastParams('cash.bankStatement.import')['createCounterparties'],
      isFalse,
    );
  });

  testWidgets('the documents of a big import load in parts of '
      'BankApi.loadBatch', (tester) async {
    final rpc = bankRpc();
    final ids = [
      for (var i = 0; i < 2 * BankApi.loadBatch + 50; i++)
        i.isEven ? receiptId : taxPaymentId,
    ];
    rpc.onValue('cash.bankStatement.import', {'created': ids});
    final picker = FakePicker(
      PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
    );
    final (_, bank) = await pumpBank(tester, rpc, picker);
    await bank.chooseFile();
    rpc.batchSizes.clear();
    await bank.import();
    expect(rpc.batchSizes, [BankApi.loadBatch, BankApi.loadBatch, 50]);
    expect(rpc.count('doc.get'), ids.length);
    expect(bank.created.rowCount, ids.length);
  });

  testWidgets('a part whose batch fails gives its documents as errors; '
      'the other parts load', (tester) async {
    final rpc = bankRpc();
    final ids = [
      for (var i = 0; i < 2 * BankApi.loadBatch + 50; i++)
        i.isEven ? receiptId : taxPaymentId,
    ];
    rpc.onValue('cash.bankStatement.import', {'created': ids});
    final picker = FakePicker(
      PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
    );
    final (app, bank) = await pumpBank(tester, rpc, picker);
    await bank.chooseFile();
    var batches = 0;
    // The first part is lost in transit.
    rpc.failBatch = (requests) => ++batches == 1
        ? const RpcException(code: -32000, message: 'Зв\'язок перервано')
        : null;
    await bank.import();
    expect(batches, 3);
    expect(rpc.count('doc.get'), ids.length - BankApi.loadBatch);
    expect(bank.created.rowCount, ids.length);
    expect(bank.created.row(0).cellTexts, contains('Зв\'язок перервано'));
    expect(
      app.screen.snack.message,
      startsWith('Створено документів: ${ids.length}'),
    );
  });

  testWidgets('Tab goes fields first: the account, then «Вибрати файл…» '
      '(keyboard.md §3)', (tester) async {
    final rpc = bankRpc();
    final (_, bank) = await pumpBank(tester, rpc, FakePicker(null));
    await bank.account.focus();
    await bank.keys.tab();
    expect(bank.chooseFileButton.hasFocus, isTrue);
    await bank.keys.tab();
    expect(bank.exportButton.hasFocus, isTrue);
  });

  testWidgets('keyboard: Ctrl+O chooses a file, Ctrl+Enter imports', (
    tester,
  ) async {
    final rpc = bankRpc();
    final picker = FakePicker(
      PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
    );
    final (_, bank) = await pumpBank(tester, rpc, picker);
    await bank.chooseFileByKeyboard();
    expect(picker.calls, 1);
    expect(rpc.count('cash.bankStatement.preview'), 1);

    await bank.importByKeyboard();
    expect(rpc.count('cash.bankStatement.import'), 1);
    expect(rpc.lastParams('cash.bankStatement.import')['post'], isFalse);
  });

  testWidgets('without an account the file waits; parse errors offer retry', (
    tester,
  ) async {
    final rpc = bankRpc(
      accounts: [
        _account(seaAccId, 'СЕА ПДВ', 'VAT'),
        _account(currentAccId, 'Депозит', 'DEPOSIT'),
      ],
    );
    final picker = FakePicker(
      PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
    );
    final (_, bank) = await pumpBank(tester, rpc, picker);
    await bank.chooseFile();
    expect(
      bank,
      showsText('Оберіть банківський рахунок, на який отримано виписку.'),
    );
    expect(rpc.count('cash.bankStatement.preview'), 0);
  });

  testWidgets('server parse errors are shown with retry', (tester) async {
    final rpc = bankRpc()
      ..onError(
        'cash.bankStatement.preview',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилка перевірки даних',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'content', 'message': 'Рахунок у файлі не збігається'},
            ],
          },
        ),
      );
    final picker = FakePicker(
      PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
    );
    final (_, bank) = await pumpBank(tester, rpc, picker);
    await bank.chooseFile();
    final error = bank.parseError;
    expect(error, showsText('Помилка перевірки даних'));
    expect(error, showsText('• Рахунок у файлі не збігається'));

    rpc.onValue('cash.bankStatement.preview', {'lines': parsedLines});
    await error.retry();
    expect(rpc.count('cash.bankStatement.preview'), 2);
    expect(bank.preview, showsText('Податковий платіж'));
  });

  testWidgets('cancelling the file dialog changes nothing', (tester) async {
    final rpc = bankRpc();
    final picker = FakePicker(null);
    final (_, bank) = await pumpBank(tester, rpc, picker);
    await bank.chooseFile();
    expect(picker.calls, 1);
    expect(bank.fileName, isNotShown);
    expect(rpc.count('cash.bankStatement.preview'), 0);
  });

  testWidgets('server summary, checks, duplicates and import errors', (
    tester,
  ) async {
    final rpc = bankRpc()
      ..onValue('cash.bankStatement.preview', {
        'summary': {
          'iban': 'UA213223130000026007233566001',
          'currency': 'UAH',
          'periodFrom': '2026-03-01',
          'periodTo': '2026-03-31',
          'openingBalance': '20000.00',
          'closingBalance': '21174.50',
          'totalIn': '0.00',
          'totalOut': '375.50',
          'documents': 3,
          'new': 2,
          'duplicates': 1,
          'recognized': 1,
        },
        'checks': [
          {
            'severity': 'WARNING',
            'code': 'cash.statement_opening_differs_from_ledger',
            'message':
                'Залишок на початок 01.03.2026 за обліком 19000.00, а за '
                'випискою 20000.00',
          },
          {
            'severity': 'INFO',
            'code': 'cash.statement_balance_ok',
            'message': 'Залишки у виписці сходяться',
          },
        ],
        'lines': [
          {
            ...parsedLines[0],
            'status': 'duplicate',
            'duplicateOf': receiptId,
            r'duplicateOf$': 'Надходження на банківський рахунок БН-000001',
          },
          {
            ...parsedLines[1],
            'match': {
              ...asJsonMap(parsedLines[1]['match']),
              'kind': 'bankFee',
              'operation': 'BANK_FEE',
              r'operation$': 'Банківська комісія',
            },
          },
          parsedLines[2],
        ],
      })
      ..onValue('cash.bankStatement.import', {
        'created': [taxPaymentId],
        'posted': <String>[],
        'skipped': [
          {
            'index': 1,
            'reason': 'Уже відображено документом «Надходження БН-000001»',
          },
        ],
        'errors': [
          {
            'index': 2,
            'docId': taxPaymentId,
            'message':
                'Чернетку БВ-000001 збережено, але не проведено: '
                'недостатньо коштів',
          },
        ],
      });
    final picker = FakePicker(
      PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
    );
    final (app, bank) = await pumpBank(tester, rpc, picker);
    await bank.chooseFile();

    expect(
      bank.fileSummary.value,
      'UA213223130000026007233566001 (UAH) • 01.03.2026–31.03.2026 • '
      'Залишок: 20${nbsp}000,00 → 21${nbsp}174,50 • Нових: 2, уже в обліку: 1',
    );
    // The totals are the server's: the receipt already in the books is not
    // imported, so the server's receipts are 0,00 (the lines hold 1 200,00).
    expect(
      bank.summary.value,
      'Рядків: 3 • Розпізнано: 2 (67 %) • Надходження: 0,00 • '
      'Списання: 375,50',
    );
    // Warnings are shown, informational checks are not.
    expect(bank.check('cash.statement_opening_differs_from_ledger'), isShown);
    expect(bank.check('cash.statement_balance_ok'), isNotShown);
    expect(
      bank.preview,
      showsText('Уже в обліку: Надходження на банківський рахунок БН-000001'),
    );
    expect(bank.preview, showsText('Новий', times: 2));
    expect(app.screen, showsText('Новий', times: 2));
    expect(bank.preview, showsText('Комісія банку'));
    expect(
      bank.preview,
      showsText('Списання з банківського рахунку: Банківська комісія'),
    );

    await bank.togglePost();
    await bank.import();
    expect(
      bank,
      showsText(
        'Рядок 2: Чернетку БВ-000001 збережено, але не проведено: '
        'недостатньо коштів',
      ),
    );
    expect(
      bank,
      showsText(
        'Пропущено рядок 1: Уже відображено документом «Надходження БН-000001»',
      ),
    );
    expect(
      app.screen,
      showsText('Створено документів: 1, пропущено рядків: 1, з помилками: 1'),
    );
  });

  testWidgets('a statement with nothing new cannot be imported', (
    tester,
  ) async {
    final rpc = bankRpc()
      ..onValue('cash.bankStatement.preview', {
        'lines': [
          for (final l in parsedLines) {...l, 'status': 'duplicate'},
        ],
      });
    final picker = FakePicker(
      PickedFile(name: 'kl_to_1c.txt', bytes: statementBytes),
    );
    final (app, bank) = await pumpBank(tester, rpc, picker);
    await bank.chooseFile();
    expect(app.screen, showsText('Уже в обліку', times: 3));
    expect(bank.preview.columnTexts('Стан'), List.filled(3, 'Уже в обліку'));
    expect(bank.importButton, isShown);
    expect(bank.importButton.isEnabled, isFalse);
  });
}
