import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/formatters.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/assets/assets_module.dart';
import 'package:oblik/features/localtax/localtax_module.dart';
import 'package:oblik/modules.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';
import '../closing/closing_fixtures.dart';
import 'asset_panels_harness.dart';

const _assetId = '0192f000-0000-7000-8000-00000000a501';

final _fixedAssetType = <String, Object?>{
  'code': 'fixed_asset',
  'label': 'Необоротний актив',
  'labelPlural': 'Необоротні активи',
  'hierarchical': false,
  'orgScoped': true,
  'fields': [
    {'name': 'inventoryNumber', 'label': 'Інвентарний номер', 'kind': 'STRING'},
  ],
};

/// Van: cost 360 000.00, straight line over 60 months → 6 000.00 a month;
/// 11 months used by 31.12.2026 → wear 66 000.00, book value 294 000.00.
final _card = <String, Object?>{
  'asset': _assetId,
  r'asset$': 'Автомобіль вантажний (фургон)',
  'inventoryNumber': '0003',
  'status': 'inUse',
  r'status$': 'В експлуатації',
  'commissionedOn': '2026-01-15',
  'disposedOn': null,
  'account': '105',
  'depreciationAccount': '131',
  'expenseAccount': '93',
  'method': 'STRAIGHT_LINE',
  r'method$': 'Прямолінійний',
  'usefulLife': 60,
  'monthsUsed': 11,
  'residualValue': '0.00',
  'cost': '360000.00',
  'accumulated': '66000.00',
  'bookValue': '294000.00',
  'tax': {
    'group': '5',
    r'group$': 'Група 5 — транспортні засоби',
    r'method$': 'Прямолінійний',
    'usefulLife': 60,
    'cost': '360000.00',
    'accumulated': '66000.00',
    'bookValue': '294000.00',
  },
};

JsonMap _row(String period, int month) {
  // 6 000.00 a month: accumulated = 6 000 × month, book = 360 000 − that.
  final acc = 6000 * month;
  final book = 360000 - acc;
  return {
    'period': period,
    'month': month,
    'accounting': '6000.00',
    'accountingAccumulated': '$acc.00',
    'bookValue': '$book.00',
    'tax': '6000.00',
    'taxAccumulated': '$acc.00',
    'taxBookValue': '$book.00',
  };
}

FakeRpc _rpc({JsonMap? card}) {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [...catalogTypes, _fixedAssetType])
    ..onValue('catalog.get', {
      'id': _assetId,
      'code': 'ОЗ-0003',
      'name': 'Автомобіль вантажний (фургон)',
      'isGroup': false,
      'parent': null,
      'deletionMark': false,
      'data': {'inventoryNumber': '0003'},
    })
    ..on('assets.card.get', (p) => card ?? _card)
    ..onValue('assets.depreciationSchedule.get', {
      'asset': _assetId,
      'planned': false,
      'rows': [_row('2026-02', 1), _row('2026-03', 2), _row('2026-04', 3)],
    });
  return rpc;
}

void main() {
  testWidgets('a fixed asset card shows its state on a date and the '
      'depreciation schedule', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs/fixed_asset/$_assetId',
    );
    final panels = app.harness(AssetPanelsHarness.kind);
    // The business date of the fixtures is 20.03.2026.
    expect(rpc.lastParams('assets.card.get'), {
      'asset': _assetId,
      'date': '2026-03-20',
    });
    expect(panels, showsText('В експлуатації'));
    expect(panels.balance('acc-cost'), '360 000,00');
    expect(panels.balance('acc-accumulated'), '66 000,00');
    expect(panels.balance('tax-book'), '294 000,00');
    expect(
      panels,
      showsText('Податковий облік · Група 5 — транспортні засоби'),
    );
    expect(panels, showsText('105 / 131 / 93'));

    await panels.showSchedule();
    expect(rpc.lastParams('assets.depreciationSchedule.get'), {
      'asset': _assetId,
    });
    expect(panels.schedule, showsText('Квітень 2026'));
    expect(panels.schedule, showsText('12 000,00', times: 2)); // БО and ПО wear
    expect(panels.schedule, showsText('342 000,00', times: 2));
  });

  testWidgets('an asset held for sale shows both tax sums frozen at the '
      'reclassification', (tester) async {
    // Cost 500 000.00, accumulated depreciation 200 000.00, tax depreciation
    // 150 000.00 on 30.09.2026; 286 is marked down to 240 000.00 on 31.12.2026.
    // The tax side keeps 350 000.00 and the residual value moved to 286,
    // 300 000.00: the rows 1.2.2 and 1.1.2 of the sale.
    final rpc = _rpc(
      card: {
        ..._card,
        'status': 'HELD_FOR_SALE',
        r'status$': 'Утримується для продажу',
        'cost': '0.00',
        'accumulated': '0.00',
        'bookValue': '240000.00',
        'heldForSale': '240000.00',
        'tax': {
          'group': '4',
          r'group$': 'Група 4 — машини та обладнання',
          r'method$': 'Прямолінійний',
          'usefulLife': 80,
          'cost': '500000.00',
          'accumulated': '150000.00',
          'bookValue': '350000.00',
          'heldBookValue': '300000.00',
        },
      },
    );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs/fixed_asset/$_assetId',
    );
    final panels = app.harness(AssetPanelsHarness.kind);
    expect(panels, showsText('Утримується для продажу'));
    expect(panels.balance('acc-book'), '240 000,00');
    expect(panels.balance('tax-book'), '350 000,00');
    expect(panels.balance('tax-held-book'), '300 000,00');
    expect(
      panels,
      showsText(
        'Залишкова вартість на день переведення до утримуваних для продажу',
        times: 1,
      ),
    );
  });

  testWidgets('an asset in use has no sum of the reclassification', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/catalogs/fixed_asset/$_assetId',
    );
    final panels = app.harness(AssetPanelsHarness.kind);
    expect(panels.balance('tax-book'), '294 000,00');
    expect(
      panels,
      isNot(
        showsText(
          'Залишкова вартість на день переведення до утримуваних для продажу',
        ),
      ),
    );
  });

  testWidgets(
    'a low-value asset shows the write-off of the accounting policy, without a useful life and a residual value',
    (tester) async {
      // МНМА on 112 is depreciated 100 % at commissioning under the accounting
      // policy (НП(С)БО 7 п. 27); the estimates on the card mean nothing
      // (`estimates: false`).
      final rpc = _rpc(
        card: {
          ..._card,
          'account': '112',
          'depreciationAccount': '132',
          'estimates': false,
          r'method$': '100 % у першому місяці використання',
          'usefulLife': 0,
          'residualValue': '0.00',
        },
      );
      final app = await pumpApp(
        tester,
        rpc,
        location: '/catalogs/fixed_asset/$_assetId',
      );
      final panels = app.harness(AssetPanelsHarness.kind);
      expect(panels, showsText('100 % у першому місяці використання'));
      expect(panels, showsText('Строк, міс.', times: 1)); // the tax one only
      expect(panels, hidesText('Ліквідаційна вартість'));
    },
  );

  // Above the tabs, «На дату» would add a row over the head of «Проводки»;
  // under them it is part of the content of each tab, and in «Проводки» it is
  // the end of the period in its single row.
  testWidgets('on a phone «На дату» stands under the tabs, in the tab', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/catalogs/fixed_asset/$_assetId',
      window: WindowSize.phone,
    );
    final panels = app.harness(AssetPanelsHarness.kind);
    expect(
      panels.dateField.rect.top,
      greaterThanOrEqualTo(panels.tab('asset-tab-card').rect.bottom),
    );
    await panels.showSchedule();
    expect(
      panels.dateField.rect.top,
      greaterThanOrEqualTo(panels.tab('asset-tab-card').rect.bottom),
    );
    expect(
      panels.schedule.rect.top,
      greaterThanOrEqualTo(panels.dateField.rect.bottom),
    );
    // Both tabs stay in the strip, in their order.
    expect(
      panels.tab('asset-tab-schedule').rect.left,
      greaterThan(panels.tab('asset-tab-card').rect.right),
    );
  });

  testWidgets('a wide card keeps «На дату» beside the tabs', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/catalogs/fixed_asset/$_assetId',
    );
    final panels = app.harness(AssetPanelsHarness.kind);
    expect(
      panels.dateField.rect.top,
      lessThan(panels.tab('asset-tab-card').rect.bottom),
    );
  });

  // The card of a fixed asset (a core catalog) has two additions: the panels of
  // `assets` on the right and «Об'єкт оподаткування…» of `localtax` among the
  // buttons; each appears only with its module.
  for (final (without, panels, action) in [
    (null, true, true),
    ('localtax', true, false),
    ('assets', false, true),
  ]) {
    testWidgets(
      'the card of a fixed asset ${without == null ? 'with every '
                'module' : 'without the client module $without'}: panels $panels, '
      '«Об\'єкт оподаткування…» $action',
      (tester) async {
        final app = await pumpApp(
          tester,
          _rpc(),
          location: '/catalogs/fixed_asset/$_assetId',
          modules: [
            for (final m in clientModules)
              if (!identical(m, localTaxModule) || without != 'localtax')
                if (!identical(m, assetsModule) || without != 'assets') m,
          ],
        );
        final card = app.catalogItem;
        expect(card.saveAndCloseButton, isShown);
        expect(
          app.harness(AssetPanelsHarness.kind),
          panels ? isShown : isNotShown,
        );
        expect(
          card.button(const Key('action-localtax.taxObjectFromAsset')),
          action ? isShown : isNotShown,
        );
      },
    );
  }

  testWidgets('other catalogs have no asset panels', (tester) async {
    final rpc = standardRpc()..onValue('catalog.get', counterparties.first);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs/counterparty/$alphaId',
    );
    expect(app.harness(AssetPanelsHarness.kind), isNotShown);
    expect(
      app.screen.byKey(WidgetHarness.kind, const Key('asset-tab-card')),
      isNotShown,
    );
    expect(rpc.count('assets.card.get'), 0);
  });

  testWidgets('closing: the depreciation step previews the month by asset', (
    tester,
  ) async {
    final rpc = closingRpc()
      ..onValue('assets.depreciation.preview', {
        'period': '2026-03',
        'rows': [
          {
            'asset': _assetId,
            r'asset$': 'Автомобіль вантажний (фургон)',
            'inventoryNumber': '0003',
            r'method$': 'Прямолінійний',
            'expenseAccount': '93',
            'cost': '360000.00',
            'accumulatedBefore': '6000.00',
            'accounting': '6000.00',
            'tax': '6000.00',
          },
          {
            'asset': '0192f000-0000-7000-8000-00000000a502',
            r'asset$': 'Сервер бухгалтерії',
            'inventoryNumber': '0002',
            r'method$': 'Прямолінійний',
            'expenseAccount': '92',
            'cost': '48000.00',
            'accumulatedBefore': '1000.00',
            'accounting': '1000.00',
            'tax': '1000.00',
          },
        ],
        'totals': {'accounting': '7000.00', 'tax': '7000.00'},
        'diagnostics': [
          {
            'severity': 'INFO',
            'code': 'depreciation_accrued',
            'message': 'Нараховано амортизацію за березень 2026: 2 об\'єкти',
          },
        ],
      });
    await pumpApp(tester, rpc, location: '/closing?period=2026-03');
    final closing = ClosingDepreciationHarness(tester);
    await closing.selectStep('Нарахування амортизації');
    final preview = await closing.openPreview();
    expect(rpc.lastParams('assets.depreciation.preview'), {
      'org': orgId,
      'period': '2026-03',
    });
    expect(preview, showsText('Сервер бухгалтерії'));
    // 6 000.00 + 1 000.00 = 7 000.00 in both ledgers.
    expect(
      preview,
      showsText('Разом: бухгалтерська 7 000,00 грн · податкова 7 000,00 грн'),
    );
  });

  testWidgets('a phone: the card of a month of the schedule shows its '
      'depreciation on the right', (tester) async {
    // The collapsed card of the asset panels must not take the last number of
    // the row, «Залишкова (ПО)» (354 000,00 in February), as its amount. On a
    // phone the schedule is a table by default (a data panel); its cards are
    // those of any grid run in the cards layout.
    GridLayoutChoice.debugForced = GridLayout.cards;
    addTearDown(() => GridLayoutChoice.debugForced = null);
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/catalogs/fixed_asset/$_assetId',
      window: WindowSize.phone,
    );
    final panels = app.harness(AssetPanelsHarness.kind);
    await panels.tab('asset-tab-schedule').ensureVisible();
    await panels.showSchedule();
    final schedule = panels.schedule;
    await schedule.ensureVisible();
    expect(schedule.showsCards, isTrue);
    final card = schedule.card(0);
    expect(card.places.amount, 'Амортизація (БО)');
    expect(card.amount, Fmt.amount('6000.00'));
  });
}
