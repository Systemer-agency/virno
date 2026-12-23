import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/statement_file.dart';
import 'package:oblik/features/retail/retail_page/retail_page.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_help.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/permits.dart';
import '../../../support/test_app.dart';
import '../../fop/fop_page/fop_page_harness.dart' show PatternTexts;
import 'retail_page_harness.dart';

const _storeId = '0192f000-0000-7000-8000-0000000005a1';

const _file = '''
[{"prroFiscalNumber":"4000123456","zFiscalNumber":"Z-1234","shiftNumber":17,
  "closedAt":"2026-03-10T21:05:00",
  "payments":{"cash":"7200.00","card":"4800.00","other":"0.00"},
  "goods":[{"sku":"A-1","name":"Товар А","qty":"70","amount":"7000.00","rate":"20"},
           {"sku":"B-1","name":"Товар Б","qty":"100","amount":"5000.00","rate":"20"}]},
 {"prroFiscalNumber":"4000123456","zFiscalNumber":"Z-1235","shiftNumber":18,
  "closedAt":"2026-03-11T21:00:00",
  "payments":{"cash":"500.00"},
  "goods":[{"sku":"X","name":"Невідомий","qty":"1","amount":"500.00","rate":"20"}]}]
''';

FakeRpc _rpc({bool withStore = true, String? noCreate}) {
  final rpc = standardRpc();
  final base = rpc;
  rpc.on('catalog.list', (p) {
    if (p['type'] == 'retail.store') {
      final stores = page([
        if (withStore)
          {
            'id': _storeId,
            'type': 'retail.store',
            'code': '00001',
            'name': 'Магазин №1',
            'isGroup': false,
            'deletionMark': false,
            'data': {'prroFiscalNumber': '4000123456'},
          },
      ]);
      return noCreate == null ? stores : createRefused(stores, noCreate);
    }
    if (p['type'] == 'organization') {
      // An organization with retail trade («Роздріб» is shown with
      // `hasRetail`).
      return page([
        {
          ...organizations.first,
          'data': {
            ...(organizations.first['data']! as Map<String, Object?>),
            'hasRetail': true,
          },
        },
      ]);
    }
    return page(const []);
  });
  base.on(
    'retail.zReport.import',
    (p) => p['dryRun'] == true
        ? _preview
        : {
            'created': [
              {
                'id': 'doc-1',
                'number': 'ЗРП-000001',
                'date': '2026-03-10',
                'prroFiscalNumber': '4000123456',
                'zFiscalNumber': 'Z-1234',
                'status': 'POSTED',
              },
              {
                'id': 'doc-2',
                'number': 'ЗРП-000002',
                'date': '2026-03-11',
                'prroFiscalNumber': '4000123456',
                'zFiscalNumber': 'Z-1235',
                'status': 'DRAFT',
                'problems': [
                  {
                    'code': 'retail.z_report_goods_unrecognized',
                    'message': 'Не розпізнано товари: Невідомий (код X)',
                  },
                ],
              },
            ],
            'skipped': <Object?>[],
          },
  );
  return rpc;
}

/// The dry run of [_file] (`dryRun: true`): what the import will do.
const _preview = {
  'dryRun': true,
  'result': {
    'created': [
      {
        'index': 0,
        'id': 'doc-1',
        'number': 'ЗРП-000001',
        'date': '2026-03-10',
        'prroFiscalNumber': '4000123456',
        'zFiscalNumber': 'Z-1234',
        'status': 'POSTED',
        'shiftNumber': 17,
        'cash': '7200.00',
        'card': '4800.00',
        'other': '0.00',
        'sales': '12000.00',
        'returns': '0.00',
        'goods': 2,
        'returnGoods': 0,
        'goodsTotal': '12000.00',
        'returnGoodsTotal': '0.00',
      },
      {
        'index': 1,
        'id': 'doc-2',
        'number': 'ЗРП-000002',
        'date': '2026-03-11',
        'prroFiscalNumber': '4000123456',
        'zFiscalNumber': 'Z-1235',
        'status': 'DRAFT',
        'problems': [
          {
            'code': 'retail.z_report_goods_unrecognized',
            'message': 'Не розпізнано товари: Невідомий (код X)',
          },
        ],
        'shiftNumber': 18,
        'cash': '500.00',
        'card': '0.00',
        'other': '0.00',
        'sales': '500.00',
        'returns': '0.00',
        'goods': 1,
        'returnGoods': 0,
        'goodsTotal': '500.00',
        'returnGoodsTotal': '0.00',
      },
    ],
    'skipped': <Object?>[],
    'totals': {
      'reports': 2,
      'cash': '7700.00',
      'card': '4800.00',
      'other': '0.00',
      'sales': '12500.00',
      'returns': '0.00',
    },
  },
  'changes': <Object?>[],
  'postings': <Object?>[],
};

void main() {
  testWidgets('a Z-report file is previewed, imported into the store and '
      'the created documents are listed', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/retail?tab=import',
      overrides: [
        zFilePickerProvider.overrideWithValue(
          () async => PickedFile(
            name: 'z.json',
            bytes: Uint8List.fromList(utf8.encode(_file)),
          ),
        ),
      ],
    );
    final retail = app.harness(RetailPageHarness.kind);
    expect(app.screen, showsText('Роздріб', times: null));
    expect(app.screen, showsTextContaining('ПРРО магазину: 4000123456'));
    // There is nothing to import until a file is chosen.
    expect(retail.importButton.isEnabled, isFalse);

    await retail.pickButton.tap();
    // The preview is the dry run of the import.
    expect(rpc.lastParams('retail.zReport.import')['dryRun'], true);
    final summary = RegExp(
      r'Z-звітів у файлі: 2\. Готівка 7.700,00, картка 4.800,00',
    );
    expect(app.screen.countTextMatching(summary), 1);
    expect(retail.previewSummary.value, matches(summary));
    expect(app.screen, showsText('Z-1234'));
    expect(retail.preview, showsText('Z-1234'));

    await retail.keys.submit();
    final params = rpc.lastParams('retail.zReport.import');
    expect(params.containsKey('dryRun'), isFalse);
    expect(params['org'], orgId);
    expect(params['store'], _storeId);
    expect(params['post'], true);
    expect(jsonDecode(params['json']! as String), hasLength(2));
    expect(
      retail.result,
      showsText(
        'Створено документів: 2 (проведено 1, чернеток на розгляд 1). '
        'Пропущено: 0.',
      ),
    );
    expect(
      retail.result,
      showsText('Чернетка: Не розпізнано товари: Невідомий (код X).'),
    );
    expect(
      app.screen,
      showsText('Чернетка: Не розпізнано товари: Невідомий (код X).'),
    );
  });

  // This covers the same case as in the statement import.
  testWidgets('a draft of the import opened and posted: the result says so', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onValue('doc.list', {
        'items': [
          for (final (id, number) in [
            ('doc-1', 'ЗРП-000001'),
            ('doc-2', 'ЗРП-000002'),
          ])
            {
              'id': id,
              'type': 'retail.sales_report',
              'number': number,
              'date': '2026-03-11',
              'status': 'POSTED',
            },
        ],
        'hasMore': false,
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/retail?tab=import',
      overrides: [
        zFilePickerProvider.overrideWithValue(
          () async => PickedFile(
            name: 'z.json',
            bytes: Uint8List.fromList(utf8.encode(_file)),
          ),
        ),
      ],
    );
    final retail = app.harness(RetailPageHarness.kind);
    await retail.pickButton.tap();
    await retail.keys.submit();
    app.feed.push({'entity': 'DOCUMENT', 'id': 'doc-2', 'action': 'POSTED'});
    await app.screen.settle();
    expect(rpc.lastParams('doc.list')['ids'], ['doc-2']);
    expect(
      retail.result,
      showsText(
        'Створено документів: 2 (проведено 2, чернеток на розгляд 0). '
        'Пропущено: 0.',
      ),
    );
    expect(retail.result, isNot(showsTextContaining('Чернетка:')));
  });

  testWidgets('Tab goes fields first: the store, «Провести», then the '
      'buttons of the row', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/retail?tab=import');
    final retail = app.harness(RetailPageHarness.kind);
    await retail.store.focus();
    expect(retail.store.hasFocus, isTrue);
    await retail.keys.tab();
    expect(retail.postCheckbox.hasFocus, isTrue);
    await retail.keys.tab();
    expect(retail.pickButton.hasFocus, isTrue);
    await retail.keys.tab();
    expect(retail.pasteButton.hasFocus, isTrue);
  });

  testWidgets('pasted JSON with an error is explained; without stores the '
      'screen offers to create one', (tester) async {
    final rpc = _rpc()
      ..onError(
        'retail.zReport.import',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Очікується масив Z-звітів',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/retail');
    final retail = app.harness(RetailPageHarness.kind);
    // The server reads the file (a dry run) and reports what is wrong with it.
    await retail.paste('{"x":1}');
    expect(app.screen, showsTextContaining('Очікується масив Z-звітів'));
    expect(rpc.lastParams('retail.zReport.import')['dryRun'], true);
    expect(retail.importButton.isEnabled, isFalse);
    // An empty paste is no file at all, so the server is not called.
    await retail.pasteText.enterText('   ');
    await retail.pasteApplyButton.tap();
    expect(retail.fileError.value, 'Вставте JSON із Z-звітами');
  });

  testWidgets('no stores: the empty state links to a new store', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(withStore: false),
      location: '/retail',
    );
    await app.harness(RetailPageHarness.kind).newStoreButton.tap();
    expect(app.location, '/catalogs/retail.store/new');
  });

  testWidgets('no stores and no right to create one: «Створити магазин» is '
      'disabled with the reason of the server', (tester) async {
    final noCreate = refusalOf('Створення', 'для довідника «Магазин»');
    final app = await pumpApp(
      tester,
      _rpc(withStore: false, noCreate: noCreate),
      location: '/retail',
    );
    final button = app.harness(RetailPageHarness.kind).newStoreButton;
    expect(button.isEnabled, isFalse);
    expect(button.tooltip, noCreate);
    expect(app.location, '/retail');
  });

  testWidgets('F1 on the screen opens «Імпорт Z-звітів» of the retail '
      'page', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/retail',
      help: FakeHelpSource({
        'retail':
            '---\nid: retail\ntitle: Роздріб\nsection: retail\n---\n'
            '## Документи\n\n### Z-звіт {#doc-retail.sales_report}\n\n'
            '## Імпорт Z-звітів\n\nТекст.\n',
      }),
    );
    await app.screen.keys.help();
    expect(app.location, startsWith('/help/retail'), reason: app.location);
    expect(
      Uri.parse(app.location).queryParameters['anchor'],
      'імпорт-z-звітів',
    );
  });
}
