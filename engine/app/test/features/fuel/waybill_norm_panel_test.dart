import 'dart:math' as math;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/fuel/fuel_module.dart';
import 'package:oblik/features/fuel/waybill_norm_panel.dart';
import 'package:oblik/modules.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';
import 'waybill_norm_panel_harness.dart';

const _waybillId = '0192f000-0000-7000-8000-00000000f001';
const _truckId = '0192f000-0000-7000-8000-00000000f0a1';

final _waybillMeta = <String, Object?>{
  'code': 'fuel.waybill',
  'label': 'Подорожній лист',
  'labelPlural': 'Подорожні листи',
  'module': 'fuel',
  'fields': [
    {
      'name': 'vehicle',
      'label': 'Транспортний засіб',
      'kind': 'REF',
      'refType': 'vehicle',
      'required': true,
    },
    {
      'name': 'odometerOut',
      'label': 'Одометр при виїзді, км',
      'kind': 'DECIMAL',
    },
    {
      'name': 'odometerIn',
      'label': 'Одометр при поверненні, км',
      'kind': 'DECIMAL',
    },
    {'name': 'fuelIn', 'label': 'Залишок при поверненні, л', 'kind': 'QTY'},
  ],
  'tables': [
    {
      'name': 'routes',
      'label': 'Маршрут',
      'fields': [
        {
          'name': 'kind',
          'label': 'Вид ділянки',
          'kind': 'ENUM',
          'enumValues': [
            {'value': 'CITY', 'label': 'Місто'},
            {'value': 'OUTSIDE', 'label': 'За містом'},
          ],
        },
        {'name': 'km', 'label': 'Пробіг, км', 'kind': 'DECIMAL'},
        {'name': 'tkm', 'label': 'Ткм', 'kind': 'DECIMAL'},
      ],
    },
  ],
  'postable': true,
};

/// The truck of the case, 50 + 40 − 22 = 68,00 l against a norm of 63,45 l: the
/// server's header has an actual consumption of 68,000, 4,550 above the norm
/// and no saving (`fuel.waybill` calc, mod-fuel).
JsonMap _waybill({
  String actual = '68.000',
  String over = '4.550',
  String economy = '0.000',
}) => {
  'id': _waybillId,
  'type': 'fuel.waybill',
  'org': orgId,
  'number': 'ПЛ-000001',
  'date': '2026-01-20',
  'status': 'DRAFT',
  'version': 1,
  'header': {
    'vehicle': _truckId,
    r'vehicle$': 'Вантажний бортовий АА 0002 ВВ',
    'odometerOut': '180000',
    'odometerIn': '180200',
    'fuelOut': '50.000',
    'refuelQty': '40.000',
    'fuelIn': '22.000',
    'normQty': '63.450',
    'actualQty': actual,
    'overNormQty': over,
    'economyQty': economy,
  },
  'tables': {
    'routes': [
      {'kind': 'CITY', 'km': '40', 'tkm': '200'},
      {'kind': 'OUTSIDE', 'km': '160', 'tkm': '800'},
    ],
  },
  'totals': <String, Object?>{},
};

/// The response of fuel.norm.calculate for the route of the case: 0,01 × (25 ×
/// 40 + 1,3 × 200) × 1,14 = 14,364 and 0,01 × (25 × 160 + 0,9 × 800) × 1,04 =
/// 49,088; 63,452 → 63,45.
final _calc = <String, Object?>{
  'baseNorm': '25',
  'normQty': '63.450',
  'orderId': null,
  'warnings': <Object?>[],
  'rows': [
    {
      'part': 'ROUTE',
      'kind': 'CITY',
      'km': '40',
      'tkm': '200',
      'percent': '14',
      'formula': '0,01 × (25,0 × 40 + 1,3 × 200) × (1 + 0,01 × 14) = 14,364',
      'qty': '14.364',
    },
    {
      'part': 'ROUTE',
      'kind': 'OUTSIDE',
      'km': '160',
      'tkm': '800',
      'percent': '4',
      'formula': '0,01 × (25,0 × 160 + 0,9 × 800) × (1 + 0,01 × 4) = 49,088',
      'qty': '49.088',
    },
  ],
};

void main() {
  test('the parameters of fuel.norm.calculate follow the form', () {
    final doc = Document.fromJson(_waybill());
    expect(normCalcParams(doc), {
      'org': orgId,
      'vehicle': _truckId,
      'date': '2026-01-20',
      'routes': [
        {'kind': 'CITY', 'km': '40', 'tkm': '200'},
        {'kind': 'OUTSIDE', 'km': '160', 'tkm': '800'},
      ],
    });
    final noVehicle = Document.fromJson({
      ..._waybill(),
      'header': <String, Object?>{},
    });
    expect(normCalcParams(noVehicle), isNull);
  });

  test('the fact, the overrun and the saving are those of the server\'s '
      'header; the norm — of the live calculation', () {
    final s = NormSummary.of(Document.fromJson(_waybill()), '63.450');
    expect(
      (s.norm, s.actual, s.over, s.economy),
      ('63.450', '68.000', '4.550', '0.000'),
    );
    expect((s.isOver, s.isEconomy), (true, false));
  });

  testWidgets('the waybill form shows the norm by segments and the '
      'consumption above it in the warning tone', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.documentTypes', [...documentTypes, _waybillMeta])
      ..onValue('doc.get', _waybill())
      ..on('fuel.norm.calculate', (p) => _calc);
    final app = await pumpApp(tester, rpc, location: '/documents/$_waybillId');
    await tester.pump(normCalcDebounce);
    await tester.pumpAndSettle();
    expect(rpc.lastParams('fuel.norm.calculate'), {
      'org': orgId,
      'vehicle': _truckId,
      'date': '2026-01-20',
      'routes': [
        {'kind': 'CITY', 'km': '40', 'tkm': '200'},
        {'kind': 'OUTSIDE', 'km': '160', 'tkm': '800'},
      ],
    });
    final panel = app.harness(WaybillNormPanelHarness.kind);
    expect(app.screen, showsText('Розрахунок норми'));
    expect(
      panel,
      showsText('0,01 × (25,0 × 40 + 1,3 × 200) × (1 + 0,01 × 14) = 14,364'),
    );
    expect(app.screen, showsText('Перевитрата 4,55 л'));
    expect(panel.overNorm, isShown);
    expect(panel.warnings.exists, isFalse);
  });

  testWidgets('the warnings of the calculation are shown whole: what, why '
      'and what to do', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.documentTypes', [...documentTypes, _waybillMeta])
      ..onValue('doc.get', _waybill())
      ..on(
        'fuel.norm.calculate',
        (p) => {
          ..._calc,
          'warnings': [
            {
              'field': '',
              'code': 'fuel.norm_order_missing',
              'message': 'Наказу про норми на 20.01.2026 немає.',
              'fix': {
                'kind': 'ACTION',
                'target': 'CATALOG',
                'object': 'fuel.norm_order',
                'how': 'Внесіть наказ про норми витрат пального.',
              },
            },
          ],
        },
      );
    final app = await pumpApp(tester, rpc, location: '/documents/$_waybillId');
    await tester.pump(normCalcDebounce);
    await tester.pumpAndSettle();
    final warnings = app.harness(WaybillNormPanelHarness.kind).warnings;
    expect(warnings.codes, ['fuel.norm_order_missing']);
    expect(warnings.banners.single.details, [
      'Внесіть наказ про норми витрат пального.',
    ]);
  });

  testWidgets('the overrun and the saving are the server\'s figures: the '
      'panel shows what the header says, it compares nothing itself', (
    tester,
  ) async {
    // The server computed a saving of 3,45 l (the fact 60,00 by the policy
    // «за нормою»…): the panel shows it, though the tank fields of the
    // form would give 68 l.
    final rpc = standardRpc()
      ..onValue('meta.documentTypes', [...documentTypes, _waybillMeta])
      ..onValue(
        'doc.get',
        _waybill(actual: '60.000', over: '0.000', economy: '3.450'),
      )
      ..on('fuel.norm.calculate', (p) => _calc);
    final app = await pumpApp(tester, rpc, location: '/documents/$_waybillId');
    await tester.pump(normCalcDebounce);
    await tester.pumpAndSettle();
    final panel = app.harness(WaybillNormPanelHarness.kind);
    expect(panel.economy, isShown);
    expect(panel.economy.label, 'Економія 3,45 л');
    expect(panel.overNorm, isNotShown);
    expect(panel, showsText('Перевитрата: 0,00 л'));
    expect(panel, showsText('Факт: 60,00 л'));
    expect(panel, showsText('Норма: 63,45 л'));
  });

  testWidgets('other documents have no norm panel', (tester) async {
    final rpc = standardRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/new/manual_operation',
    );
    expect(app.screen, hidesText('Розрахунок норми'));
    expect(rpc.count('fuel.norm.calculate'), 0);
  });

  testWidgets('without the client module fuel the waybill is the generic '
      'form, with no norm panel', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.documentTypes', [...documentTypes, _waybillMeta])
      ..onValue('doc.get', _waybill())
      ..on('fuel.norm.calculate', (p) => _calc);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$_waybillId',
      modules: [
        for (final m in clientModules)
          if (!identical(m, fuelModule)) m,
      ],
    );
    await tester.pump(normCalcDebounce);
    await tester.pumpAndSettle();
    expect(app.screen, showsText('Подорожній лист'));
    expect(app.harness(WaybillWithNormHarness.kind), isNotShown);
    expect(app.screen, hidesText('Розрахунок норми'));
    expect(rpc.count('fuel.norm.calculate'), 0);
  });

  group('the panel collapses', () {
    FakeRpc waybillRpc({Map<String, Object?> header = const {}}) =>
        standardRpc()
          ..onValue('meta.documentTypes', [...documentTypes, _waybillMeta])
          ..onValue('doc.get', {
            ..._waybill(),
            if (header.isNotEmpty) 'header': header,
          })
          ..onValue('ui.prefs.set', <String, Object?>{})
          ..on('fuel.norm.calculate', (p) => _calc);

    Future<TestApp> open(WidgetTester tester, FakeRpc rpc) async {
      final app = await pumpApp(
        tester,
        rpc,
        location: '/documents/$_waybillId',
      );
      await tester.pump(normCalcDebounce);
      await tester.pumpAndSettle();
      return app;
    }

    testWidgets('Alt+N collapses the panel into a strip that keeps the '
        'overrun, the choice is stored, the strip expands it', (tester) async {
      final rpc = waybillRpc();
      final app = await open(tester, rpc);
      final form = app.harness(WaybillWithNormHarness.kind);
      expect(form.panel, isShown);
      expect(form.expandButton, isNotShown);

      await form.toggleByKey();
      expect(form.panel, isNotShown);
      expect(form.expandButton, isShown);
      expect(form, showsTooltip('Перевитрата 4,55 л'));
      expect(rpc.lastParams('ui.prefs.set'), {
        'values': {
          'split.$waybillPanelId': {'f': waybillPanelShare, 'c': true},
        },
      });

      await form.expandButton.tap();
      expect(form.panel, isShown);
      expect(rpc.lastParams('ui.prefs.set'), {
        'values': {
          'split.$waybillPanelId': {'f': waybillPanelShare, 'c': false},
        },
      });

      await form.panel.collapseButton.tap();
      expect(form.panel, isNotShown);
    });

    testWidgets(
      'the strip of a collapsed panel stands in the edge of the page: '
      'the fields keep the width they have without a panel',
      (tester) async {
        final app = await open(tester, waybillRpc());
        final form = app.harness(WaybillWithNormHarness.kind);
        await form.toggleByKey();
        final strip = form.expandButton.rect;
        final fields = [
          for (final f in form.all(FieldHarness.kind)) f.rect.right,
        ].reduce(math.max);
        expect(strip.left, greaterThanOrEqualTo(fields));
        expect(form.rect.right - fields, lessThanOrEqualTo(DsPage.gutter + 1));
      },
    );

    testWidgets('a panel the user collapsed opens collapsed', (tester) async {
      final rpc = waybillRpc()
        ..onValue('ui.prefs.get', {
          'values': {
            'split.$waybillPanelId': {'f': 0.3, 'c': true},
          },
        });
      final app = await open(tester, rpc);
      final form = app.harness(WaybillWithNormHarness.kind);
      expect(form.panel, isNotShown);
      expect(form.expandButton, isShown);
    });

    testWidgets('a form too narrow for two columns of fields beside the '
        'panel shows it collapsed; Alt+N opens it without storing', (
      tester,
    ) async {
      final rpc = waybillRpc();
      final app = await open(tester, rpc);
      tester.view.physicalSize = const Size(1300, 1000);
      await tester.pumpAndSettle();
      final form = app.harness(WaybillWithNormHarness.kind);
      expect(form.panel, isNotShown);
      expect(form.expandButton, isShown);

      await form.toggleByKey();
      expect(form.panel, isShown);
      expect(rpc.count('ui.prefs.set'), 0);

      await form.toggleByKey();
      expect(form.panel, isNotShown);
    });

    testWidgets('on a phone the open panel takes the place of the fields; '
        'a finger sees its buttons without the key', (tester) async {
      final rpc = waybillRpc();
      final app = await open(tester, rpc);
      tester.view.physicalSize = WindowSize.phone;
      await tester.pumpAndSettle();
      final form = app.harness(WaybillWithNormHarness.kind);
      expect(form.panel, isNotShown);
      expect(
        form.expandButton.tooltip,
        'Розрахунок норми — розгорнути (Alt+N)',
      );

      await form.expandButton.touch();
      expect(form.panel, isShown);
      expect(form.panel.rect.width, greaterThan(form.rect.width * 0.9));
      expect(form.panel.collapseButton.tooltip, 'Згорнути розрахунок норми');
      expect(rpc.count('ui.prefs.set'), 0);

      await form.panel.collapseButton.touch();
      expect(form.panel, isNotShown);
      expect(form.expandButton.tooltip, 'Розрахунок норми — розгорнути');
    });

    testWidgets('without a vehicle the panel takes only the strip', (
      tester,
    ) async {
      final rpc = waybillRpc(header: {'odometerOut': '180000'});
      final app = await open(tester, rpc);
      final form = app.harness(WaybillWithNormHarness.kind);
      expect(form.panel, isNotShown);
      expect(form.expandButton, isShown);
      expect(
        form,
        showsTooltip(
          'Оберіть транспортний засіб — норма рахується за наказом, '
          'чинним на дату листа',
        ),
      );
      await form.toggleByKey();
      expect(form.panel, isNotShown);
      expect(rpc.count('fuel.norm.calculate'), 0);
    });
  });
}
