import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/reports/report_params.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// «Регістри накопичення» as the server describes it: `register` lists the
/// registers, `groupN` all dimensions with `dimOf`.
final _registerReport = <String, Object?>{
  'code': 'register_report',
  'label': 'Регістри накопичення',
  'module': 'engine',
  'params': [
    {
      'name': 'org',
      'label': 'Організація',
      'kind': 'REF',
      'refType': 'organization',
    },
    {'name': 'from', 'label': 'Період з', 'kind': 'DATE'},
    {'name': 'to', 'label': 'по', 'kind': 'DATE'},
    {
      'name': 'register',
      'label': 'Регістр',
      'kind': 'ENUM',
      'required': true,
      'enumSource': 'REGISTERS',
      'enumValues': [
        {'value': 'stock', 'label': 'Товари на складах'},
        {'value': 'settlements', 'label': 'Розрахунки з контрагентами'},
      ],
    },
    for (final n in [1, 2, 3]) ...[
      {
        'name': 'group$n',
        'label': 'Групування $n',
        'kind': 'ENUM',
        'dimOf': 'register',
        'enumValues': _allDims,
      },
      {
        'name': 'value$n',
        'label': 'Значення $n',
        'kind': 'STRING',
        'hidden': true,
      },
    ],
  ],
};

const _allDims = [
  {'value': 'warehouse', 'label': 'Склад'},
  {'value': 'item', 'label': 'Номенклатура'},
  {'value': 'batch', 'label': 'Партія'},
  {'value': 'counterparty', 'label': 'Контрагент'},
  {'value': 'contract', 'label': 'Договір'},
];

final _registers = [
  {
    'code': 'stock',
    'label': 'Товари на складах',
    'kind': 'BALANCE',
    'dims': [
      {'name': 'warehouse', 'label': 'Склад', 'refType': 'warehouse'},
      {'name': 'item', 'label': 'Номенклатура', 'refType': 'item'},
      {'name': 'batch', 'label': 'Партія', 'refType': 'document'},
    ],
    'resources': [
      {'name': 'qty', 'label': 'Кількість', 'kind': 'QTY'},
      {'name': 'amount', 'label': 'Сума', 'kind': 'AMOUNT'},
    ],
  },
  {
    'code': 'settlements',
    'label': 'Розрахунки з контрагентами',
    'kind': 'BALANCE',
    'dims': [
      {
        'name': 'counterparty',
        'label': 'Контрагент',
        'refType': 'counterparty',
      },
      {'name': 'contract', 'label': 'Договір', 'refType': 'contract'},
    ],
    'resources': [
      {'name': 'amount', 'label': 'Сума', 'kind': 'AMOUNT'},
    ],
  },
];

ReportMeta get _meta => ReportMeta.fromJson(_registerReport);

ReportFormContext get _ctx => ReportFormContext(
  registers: {
    for (final r in _registers) r['code']! as String: RegisterMeta.fromJson(r),
  },
);

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.reports', [...reportsMeta, _registerReport])
  ..onValue('meta.registers', _registers)
  ..onValue('report.run', {
    'title': 'Регістри накопичення',
    'columns': <Object?>[],
  });

List<String> _choices(FieldMeta f) => [for (final e in f.enumValues) e.label];

void main() {
  group('reportFormFields', () {
    test('a grouping offers only the dimensions of the chosen register', () {
      final fields = reportFormFields(_meta.params, {
        'register': 'stock',
      }, _ctx);
      final group1 = fields.firstWhere((f) => f.name == 'group1');
      expect(_choices(group1), ['Склад', 'Номенклатура', 'Партія']);
      final other = reportFormFields(_meta.params, {
        'register': 'settlements',
      }, _ctx).firstWhere((f) => f.name == 'group2');
      expect(_choices(other), ['Контрагент', 'Договір']);
    });

    // «Групування 1–3» offered ~20 dimensions of all registers
    // while «Регістр» was empty.
    test('without a register the groupings are read-only with a hint', () {
      for (final params in [
        const <String, Object?>{},
        {'register': ''},
      ]) {
        final fields = reportFormFields(_meta.params, params, _ctx);
        for (final n in ['group1', 'group2', 'group3']) {
          final g = fields.firstWhere((f) => f.name == n);
          expect(g.readOnly, isTrue, reason: n);
          expect(g.hint, registerFirstHint);
          expect(g.enumValues, isEmpty);
        }
      }
      final register = reportFormFields(
        _meta.params,
        const {},
        _ctx,
      ).firstWhere((f) => f.name == 'register');
      expect(register.readOnly, isFalse);
    });

    test('a register unknown to meta.registers — all dimensions', () {
      final old = reportFormFields(_meta.params, {
        'register': 'stock',
      }, const ReportFormContext()).firstWhere((f) => f.name == 'group1');
      expect(old.enumValues.length, _allDims.length);
      expect(old.readOnly, isFalse);
      expect(old.hint, isNull);
    });

    test('hidden value filters are not shown as fields', () {
      final names = [
        for (final f in reportFormFields(_meta.params, {
          'register': 'stock',
          'value1': 'w-1',
        }, _ctx))
          f.name,
      ];
      expect(names, isNot(contains('value1')));
      expect(names, containsAll(['register', 'group1', 'group2', 'group3']));
    });
  });

  group('localDependents', () {
    test('a new register resets every grouping and its value', () {
      expect(localDependents(_meta.params, 'register'), {
        'group1',
        'value1',
        'group2',
        'value2',
        'group3',
        'value3',
      });
    });

    test('a new grouping resets only its own value', () {
      expect(localDependents(_meta.params, 'group2'), {'value2'});
      expect(localDependents(_meta.params, 'from'), isEmpty);
    });
  });

  test('hidden filters are shown by the dimension of their grouping', () {
    final filters = hiddenFilters(_meta.params, {
      'group1': 'warehouse',
      'value1': 'w-1',
      r'value1$': 'Основний склад',
      'value2': '',
    });
    expect(filters.length, 1);
    expect(filters.single.name, 'value1');
    expect(filters.single.label, 'Склад');
    expect(filters.single.value, 'Основний склад');
  });

  testWidgets('Регістр «Товари на складах» → Групування 1 has only its dims; '
      'a new register resets the groupings', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location:
          '/reports/register_report?register=settlements&group1=counterparty'
          '&value1=cp-1',
    );
    final report = app.harness(ReportViewerHarness.kind);
    expect(
      report.filterChip('value1'),
      isShown,
      reason: 'the drill-down filter is shown as a chip',
    );

    // Choose «Товари на складах» in «Регістр».
    expect(report.field('register').text, 'Розрахунки з контрагентами');
    await report.field('register').choose('Товари на складах');

    expect(report.filterChip('value1'), isNotShown);
    expect(app.screen, hidesText('Контрагент'));

    // Open «Групування 1»: the dimensions of the stock register only.
    final group1 = report.field('group1');
    await group1.dropdown.open();
    expect(app.screen, showsText('Склад', times: null));
    expect(app.screen, showsText('Номенклатура', times: null));
    expect(app.screen, showsText('Партія', times: null));
    expect(app.screen, hidesText('Договір'));
    await group1.choose('Номенклатура');

    await report.run();
    final params = asJsonMap(rpc.lastParams('report.run')['params']);
    expect(params['register'], 'stock');
    expect(params['group1'], 'item');
    expect(params.containsKey('value1'), isFalse);
  });

  testWidgets('«Групування 1» is disabled with «Спершу оберіть регістр» '
      'until a register is chosen', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/register_report',
    );
    final report = app.harness(ReportViewerHarness.kind);
    final waiting = report.waitingField('group1');
    expect(waiting, isShown);
    expect(waiting, showsText('Групування 1'));
    expect(waiting, showsText(registerFirstHint));
    expect(report.waitingField('group3'), isShown);

    // A click opens nothing, so no dimensions of other registers are offered.
    await waiting.tap();
    // («Склад» is also a section of the side menu.)
    for (final dim in ['Номенклатура', 'Партія', 'Контрагент', 'Договір']) {
      expect(app.screen, hidesText(dim), reason: dim);
    }

    // Choose «Товари на складах»: the groupings become dropdowns with the
    // dimensions of this register only.
    final register = report.field('register');
    expect(register.label, 'Регістр *');
    await register.dropdown.open();
    await register.choose('Товари на складах');
    expect(report.waitingField('group1'), isNotShown);
    expect(app.screen, hidesText(registerFirstHint));
    await report.field('group1').dropdown.open();
    expect(app.screen, showsText('Номенклатура', times: null));
    expect(app.screen, hidesText('Контрагент'));
  });

  testWidgets('a drill-down level is named by its filter and shows the '
      'defaults of the report', (tester) async {
    final meta = {
      ..._registerReport,
      'params': [
        ...(_registerReport['params']! as List),
        {
          'name': 'periodicity',
          'label': 'Періодичність',
          'kind': 'ENUM',
          'default': 'NONE',
          'enumValues': [
            {'value': 'NONE', 'label': 'Без періодів'},
            {'value': 'MONTH', 'label': 'За місяцями'},
          ],
        },
      ],
    };
    final rpc = standardRpc()
      ..onValue('meta.reports', [...reportsMeta, meta])
      ..onValue('meta.registers', _registers)
      ..onValue('report.run', {
        'title': 'Регістри накопичення',
        'columns': [
          {'key': 'rowName', 'label': 'Склад', 'type': 'string'},
        ],
        'rows': [
          {
            'cells': {'rowName': 'Основний склад'},
            'drill': {
              'rowName': {
                'kind': 'REPORT',
                'code': 'register_report',
                'params': {
                  'register': 'stock',
                  'group1': 'warehouse',
                  'group2': 'item',
                  'value1': 'w-1',
                  r'value1$': 'Основний склад',
                },
              },
            },
          },
        ],
      });
    final app = await pumpApp(
      tester,
      rpc,
      location:
          '/reports/register_report?register=stock&group1=warehouse'
          '&run=1',
    );
    final report = app.harness(ReportViewerHarness.kind);
    expect(report.table.cell(0, 'Склад').text, 'Основний склад');
    await report.table.drill(0, 'Склад');
    expect(app.screen, showsText('Регістри накопичення: Основний склад'));
    expect(app.screen, showsText('Без періодів'));
    final params = asJsonMap(rpc.lastParams('report.run')['params']);
    expect(params['value1'], 'w-1');
    expect(params['periodicity'], 'NONE');
  });
}
