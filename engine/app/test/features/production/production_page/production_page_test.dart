import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/permits.dart';
import '../../../support/test_app.dart';
import 'production_page_harness.dart';

const _breadId = '0192f000-0000-7000-8000-0000000007b1';
const _materialsArticle = '0192f000-0000-7000-8000-0000000007c1';
const _wagesItem = '0192f000-0000-7000-8000-0000000007c2';
const _divisionId = '0192f000-0000-7000-8000-0000000007d1';

JsonMap _article(String id, String code, String name, String article) => {
  'expenseItem': id,
  'code': code,
  'name': name,
  'account': '23',
  'costArticle': article,
  'overheadBehavior': 'VARIABLE',
  'element': article == 'WAGES' ? 'LABOR' : 'MATERIAL',
  'typical': true,
};

FakeRpc _rpc() {
  final rpc = standardRpc();
  rpc.on('catalog.list', (p) {
    switch (p['type']) {
      case 'organization':
        return page([
          {
            ...organizations.first,
            'data': {
              ...(organizations.first['data']! as Map<String, Object?>),
              'hasProduction': true,
            },
          },
        ]);
      case 'production.bom':
        return page([
          {
            'id': 'bom-1',
            'type': 'production.bom',
            'code': '00001',
            'name': 'Хліб пшеничний — специфікація',
            'isGroup': false,
            'deletionMark': false,
            'data': {'product': _breadId, r'product$': 'Хліб пшеничний'},
          },
        ]);
    }
    return page(const []);
  });
  rpc
    ..onValue('production.costArticle.list', [
      _article(_materialsArticle, '01', 'Сировина', 'MATERIALS'),
      _article(_wagesItem, '02', 'Зарплата виробничих', 'WAGES'),
    ])
    // The command returns the expense items whose cards changed.
    ..on('production.costArticle.set', (p) => const [_wagesItem])
    ..onValue('production.divisionSettings.get', [
      {
        'division': _divisionId,
        'name': 'Пекарня',
        'kind': 'MAIN',
        'closingLevel': 1,
        'wipMethod': 'NONE',
        'directBase': 'DIRECT_MATERIALS',
        'overheadBase': 'DIRECT_WAGES',
        'capacityMeasure': 'OUTPUT_QTY',
        'normalCapacity': '10000',
        'outputKind': 'PRODUCTS',
      },
    ])
    ..onValue('production.plannedCost.calculate', {
      'item': _breadId,
      'bom': 'bom-1',
      r'bom$': 'Хліб пшеничний — специфікація',
      'rows': [
        {
          'item': _breadId,
          'article': _materialsArticle,
          r'article$': 'Сировина',
          'amount': '12.3456',
        },
      ],
      'missing': ['Дріжджі'],
    })
    ..on(
      'doc.new',
      (p) => {
        'id': null,
        'type': p['type'],
        'org': p['org'],
        'number': null,
        'date': p['date'],
        'status': 'DRAFT',
        'deletionMark': false,
        'version': 0,
        'header': <String, Object?>{},
        'tables': {'rows': <Object?>[]},
      },
    )
    ..on('doc.recalculate', (p) => asJsonMap(p['doc']))
    ..onValue('report.run', {
      'title': 'Калькуляція фактичної собівартості продукції',
      'subtitle': 'Березень 2026',
      'columns': [
        {'key': 'name', 'label': 'Стаття', 'kind': 'STRING'},
        {'key': 'actual', 'label': 'Фактична', 'kind': 'AMOUNT'},
      ],
      'rows': [
        {
          'cells': {'name': 'Хліб пшеничний', 'actual': '70977.38'},
        },
      ],
    });
  return rpc;
}

void main() {
  testWidgets('costing shows the cost sheet of the working period', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/production');
    expect(app.screen, showsText('Калькуляція', times: null));
    final params = rpc.lastParams('report.run');
    expect(params['code'], 'production.cost_sheet');
    expect(app.screen, showsText('Хліб пшеничний'));
  });

  testWidgets('cost articles are edited in place and only changed rows are '
      'written', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/production?tab=articles',
    );
    final page = app.harness(ProductionPageHarness.kind);
    expect(app.screen, showsText('Сировина'));
    await page.chooseArticle('cost', '02', 'Інші прямі витрати');
    expect(app.screen, showsTextContaining('Записати зміни: 1'));
    expect(page.articlesSaveButton.label, contains('Записати зміни: 1'));
    await page.keys.save();
    expect(rpc.lastParams('production.costArticle.set'), {
      'items': [
        {
          'expenseItem': _wagesItem,
          'costArticle': 'OTHER_DIRECT',
          'overheadBehavior': 'VARIABLE',
          'element': 'LABOR',
        },
      ],
    });
  });

  testWidgets('on a phone the commands of a tab stand under its '
      'explanation', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/production?tab=divisions',
      window: WindowSize.phone,
    );
    final page = app.harness(ProductionPageHarness.kind);
    expect(page.divisionSetupButton, isShown);
    expect(
      page.divisionSetupButton.rect.right,
      lessThanOrEqualTo(WindowSize.phone.width),
    );
  });

  testWidgets('a wide page keeps the commands of a tab on the right of its '
      'explanation', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/production?tab=divisions',
    );
    final page = app.harness(ProductionPageHarness.kind);
    expect(page.divisionSetupButton.rect.right, greaterThan(1400));
  });

  testWidgets('division settings are listed for the end of the period', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/production?tab=divisions',
    );
    expect(rpc.lastParams('production.divisionSettings.get'), {
      'org': orgId,
      'date': '2026-03-31',
    });
    final divisions = app.harness(ProductionPageHarness.kind).divisions;
    expect(app.screen, showsText('Пекарня'));
    expect(app.screen, showsText('Не оцінювати (усе на випуск)'));
    expect(divisions.cell(0, 'Підрозділ').text, 'Пекарня');
    expect(
      divisions.cell(0, 'Нормальна потужність').text,
      matches(RegExp(r'10.000 \(Кількість випуску\)')),
    );
  });

  testWidgets('the planned cost from the specification fills a new '
      '«Встановлення планової собівартості»', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/production?tab=planned');
    final page = app.harness(ProductionPageHarness.kind);
    await page.plannedProduct.choose('Хліб пшеничний');
    expect(rpc.lastParams('production.plannedCost.calculate'), {
      'org': orgId,
      'item': _breadId,
      'date': '2026-03-01',
    });
    expect(page.plannedMissing, isShown);
    await page.plannedCreateButton.tap();
    expect(
      rpc.lastParams('doc.new')['type'],
      'production.planned_cost_setting',
    );
    // The rows filled by the client go through the server before the form.
    final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
    expect(asJsonMap(sent['tables'])['rows'], [
      {
        'product': _breadId,
        'expenseItem': _materialsArticle,
        r'expenseItem$': 'Сировина',
        'amount': '12.3456',
      },
    ]);
    expect(app.location, '/documents/new/production.planned_cost_setting');
  });

  testWidgets('without «Створення» «Змінити налаштування» of the divisions '
      'is disabled with the reason of the server', (tester) async {
    final noCreate = refusalOf(
      'Створення',
      'для документів «Налаштування виробничого підрозділу»',
    );
    final rpc = _rpc()
      ..on('doc.list', (p) {
        final types = p['types'];
        final list = page(const []);
        return types is List && types.contains('production.division_setup')
            ? createRefused(list, noCreate)
            : list;
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/production?tab=divisions',
    );
    final production = app.harness(ProductionPageHarness.kind);
    expect(production.divisionSetupButton.isEnabled, isFalse);
    expect(production.divisionSetupButton.tooltip, noCreate);
  });

  testWidgets('without the right «Записати» of the cost articles says why', (
    tester,
  ) async {
    final noRun = refusalOf('Запуск', 'обробки «Виробництво»');
    final rpc = _rpc();
    refuseMethods(rpc, {'production.costArticle.set': noRun});
    final app = await pumpApp(
      tester,
      rpc,
      location: '/production?tab=articles',
    );
    final page = app.harness(ProductionPageHarness.kind);
    expect(page.articlesSaveButton.isEnabled, isFalse);
    expect(page.articlesSaveButton.tooltip, contains(noRun));
  });
}
