import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// Checks that the breadcrumbs of a drill-down of «Регістри накопичення» do not
/// repeat values, as in «Регістр «Товари на складах»: Основний склад: Основний
/// склад». The server names only the register in the title (the values are in
/// the subtitle), and the client adds the hidden filters `valueN$` to the crumb
/// once. The titles and subtitles below are what `ledgerd` returns for the demo
/// (engine `register_report`, scenario
/// `engine-core/register-report-drill-title`).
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
      ],
    },
    for (final n in [1, 2, 3]) ...[
      {
        'name': 'group$n',
        'label': 'Групування $n',
        'kind': 'ENUM',
        'dimOf': 'register',
        'enumValues': [
          {'value': 'warehouse', 'label': 'Склад'},
          {'value': 'item', 'label': 'Номенклатура'},
          {'value': 'batch', 'label': 'Партія'},
        ],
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
      {'name': 'amount', 'label': 'Сума', 'kind': 'AMOUNT'},
    ],
  },
];

const _title = 'Регістр «Товари на складах»';
const _coffee = 'Кава в зернах смажена';

Map<String, Object?> _drill(Map<String, Object?> params) => {
  'rowName': {
    'kind': 'REPORT',
    'code': 'register_report',
    'params': {'register': 'stock', ...params},
  },
};

/// `report.run` of the three levels: warehouses → items of the warehouse →
/// batches of the item.
Object? _run(JsonMap p) {
  final head = 'ТОВ «Приклад Трейд», 01.03.2025–31.03.2025; Залишки й обороти';
  if (p['value2'] != null) {
    return {
      'title': _title,
      'subtitle': '$head; Склад: Основний склад; Номенклатура: $_coffee',
      'columns': [
        {'key': 'rowName', 'label': 'Партія', 'type': 'string'},
      ],
      'rows': [
        {
          'cells': {'rowName': 'Надходження ПН-000001 від 03.03.2025'},
        },
      ],
    };
  }
  if (p['value1'] != null) {
    return {
      'title': _title,
      'subtitle': '$head; Склад: Основний склад',
      'columns': [
        {'key': 'rowName', 'label': 'Номенклатура', 'type': 'string'},
      ],
      'rows': [
        {
          'cells': {'rowName': _coffee},
          'drill': _drill({
            'group1': 'warehouse',
            'value1': 'w-1',
            r'value1$': 'Основний склад',
            'group2': 'item',
            'value2': 'i-1',
            r'value2$': _coffee,
            'group3': 'batch',
          }),
        },
      ],
    };
  }
  return {
    'title': _title,
    'subtitle': head,
    'columns': [
      {'key': 'rowName', 'label': 'Склад', 'type': 'string'},
    ],
    'rows': [
      {
        'cells': {'rowName': 'Основний склад'},
        'drill': _drill({
          'group1': 'warehouse',
          'value1': 'w-1',
          r'value1$': 'Основний склад',
          'group2': 'item',
        }),
      },
    ],
  };
}

void main() {
  testWidgets('drill-down crumbs of a register name each value once', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('meta.reports', [...reportsMeta, _registerReport])
      ..onValue('meta.registers', _registers)
      ..on('report.run', (p) => _run(asJsonMap(p['params'])));
    final app = await pumpApp(
      tester,
      rpc,
      location:
          '/reports/register_report?register=stock&group1=warehouse&run=1',
    );
    final report = app.harness(ReportViewerHarness.kind);
    expect(report.table.cell(0, 'Склад').text, 'Основний склад');
    await report.table.drill(0, 'Склад');
    expect(report.table.cell(0, 'Номенклатура').text, _coffee);
    await report.table.drill(0, 'Номенклатура');

    final crumbs = report.breadcrumbs;
    expect(crumbs, showsText(_title));
    expect(crumbs, showsText('$_title: Основний склад'));
    expect(crumbs, showsText('$_title: Основний склад, $_coffee'));
    final labels = crumbs.texts;
    expect(labels, hasLength(3));
    for (final l in labels) {
      expect(
        'Основний склад'.allMatches(l).length,
        lessThanOrEqualTo(1),
        reason: l,
      );
      expect(_coffee.allMatches(l).length, lessThanOrEqualTo(1), reason: l);
    }
  });
}
