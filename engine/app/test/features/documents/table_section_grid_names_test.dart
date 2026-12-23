// Tests the column that identifies a row of a table part: «Працівник» of
// «Нарахування зарплати» keeps the names whole, because an accountant reads the
// row by the employee, and the columns of numbers and dates that are empty in
// every row give up width first, down to their labels in two lines. The type is
// the one from the build (`meta.documentTypes` of the demo database), and the
// rows are those of a month of a small company: a salary, a bonus, a sick
// leave, with most of the seventeen columns empty.
import 'package:flutter/widgets.dart' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../harness_core/harness.dart';
import '../../support/app_fonts.dart';
import '../../support/screen_fixtures.dart';
import '../../support/test_app.dart';

const _people = [
  'Бондаренко Олена Петрівна',
  'Мельник Оксана Іванівна',
  'Ткаченко Андрій Васильович',
  'Коваленко Ігор Миколайович',
  'Шевченко Марія Степанівна',
  'Кравченко Дмитро Олегович',
  'Олійник Тетяна Василівна',
  'Мороз Сергій Анатолійович',
  'Лисенко Наталія Юріївна',
  'Гончаренко Віктор Іванович',
  'Савченко Ірина Богданівна',
];

/// A row as the demo database fills it (НЗ-000011 of «Торгівля»): a salary by
/// days, an indexation, a sick leave with its document; «Години», «Премія за
/// період з / по» and «Не оподатковується ПДФО і ВЗ» are empty in every row.
JsonMap _row(int i) {
  final sick = i == 2 || i == 7;
  return {
    'employee': sampleId(0x60, i),
    r'employee$': _people[i],
    'kind': sampleId(0x61, i % 3),
    r'kind$': sick
        ? 'Оплата перших 5 днів тимчасової непрацездатності (за рахунок '
              'роботодавця)'
        : i.isOdd
        ? 'Індексація заробітної плати'
        : 'Оплата за окладом',
    'actionPeriod': '2026-11',
    if (!i.isOdd || sick) ...{
      'dateFrom': sick ? '2026-11-09' : '2026-11-01',
      'dateTo': sick ? '2026-11-13' : '2026-11-30',
    },
    'days': i.isOdd && !sick ? 0 : 21,
    if (!i.isOdd) ...{'normDays': 21, 'workRate': '1'},
    'base': '${18000 + 1500 * i}.00',
    if (i.isOdd) 'percent': sick ? '100' : '7.6',
    'amount': '${18000 + 1500 * i}.00',
    if (sick) ...{
      'sourceDoc': sampleId(0x62, i),
      r'sourceDoc$': 'Тимчасова непрацездатність ЛН-00000$i від 19.11.2026',
    },
    'note':
        'Оклад ${18000 + 1500 * i},00 × ставка 1 × 21 / 21 роб. дн.; рядок '
        'розраховує програма при кожному збереженні',
  };
}

JsonMap _accrual() {
  final i = dumpedDocumentTypes.indexWhere(
    (t) => asJsonMap(t)['code'] == 'payroll.accrual',
  );
  final type = asJsonMap(dumpedDocumentTypes[i]);
  final doc = sampleDocument(type, id: sampleDocumentId(i));
  return {
    ...doc,
    'tables': {
      ...asJsonMap(doc['tables']),
      'accruals': [for (var r = 0; r < _people.length; r++) _row(r)],
    },
  };
}

Future<TableSectionGridHarness> _accruals(
  WidgetTester tester,
  Size window,
) async {
  final doc = _accrual();
  final app = await pumpApp(
    tester,
    screenRpc()..onValue('doc.get', doc),
    location: '/documents/${doc['id']}',
    window: window,
  );
  return app.documentForm.table('accruals');
}

/// The «Працівник» cells that the table does not show whole.
List<ClippedText> _cutNames(TableSectionGridHarness table) => [
  for (final c in table.clippedTexts())
    if (c.place.endsWith('/field:employee')) c,
];

/// The table [table] of a document of the type [type] of the build with
/// [rows], at [window].
Future<TableSectionGridHarness> _tableOf(
  WidgetTester tester,
  String type,
  String table,
  List<JsonMap> rows, {
  Size window = const Size(1280, 700),
}) async {
  final i = dumpedDocumentTypes.indexWhere((t) => asJsonMap(t)['code'] == type);
  final doc = sampleDocument(
    asJsonMap(dumpedDocumentTypes[i]),
    id: sampleDocumentId(i),
  );
  final app = await pumpApp(
    tester,
    screenRpc()..onValue('doc.get', {
      ...doc,
      'tables': {...asJsonMap(doc['tables']), table: rows},
    }),
    location: '/documents/${doc['id']}',
    window: window,
  );
  return app.documentForm.table(table);
}

void main() {
  setUpAll(loadAppFonts);

  for (final window in const [
    Size(1280, 700),
    Size(1440, 900),
    Size(1920, 1080),
    Size(2560, 1440),
  ]) {
    final size = '${window.width.toInt()}×${window.height.toInt()}';
    testWidgets('$size: the names of «Працівник» are whole', (tester) async {
      final table = await _accruals(tester, window);
      expect(_cutNames(table), isEmpty);
    });
  }

  // A date column as wide as the date alone, whose editor shares the cell with
  // the calendar button, would scroll the first digit of a typed date past the
  // left edge («1.11.2026»); an empty column narrowed to its label would open
  // its editor just as narrow.
  for (final column in const ['З', 'Премія за період з']) {
    testWidgets('1280×700: a date typed into «$column» is shown whole while '
        'it is typed', (tester) async {
      final table = await _accruals(tester, const Size(1280, 700));
      await table.select(0, 'Працівник');
      for (var i = 0; i < 20 && table.currentColumn != column; i++) {
        await table.keys.arrowRight();
      }
      expect(table.currentColumn, column);
      await table.edit();
      await table.editor.enterText('01.11.2026');
      expect(table.editor.typedTextWhole, isTrue);
      final cell = table.cell(0, column).rect;
      expect(cell.left, greaterThanOrEqualTo(table.rect.left - 0.5));
      expect(cell.right, lessThanOrEqualTo(table.rect.right + 0.5));
    }, skip: tableLayoutOnly);
  }

  testWidgets('1920×1080: the columns of numbers and dates empty in every '
      'row give their room first — down to their labels in two lines, '
      'whole', (tester) async {
    final table = await _accruals(tester, const Size(1920, 1080));
    // Seventeen columns at their minimum widths are a little wider than the
    // space available, so the table scrolls, and every name and label is whole.
    expect(_cutNames(table), isEmpty);
    final oneLine = table.headerLabel('Дні').labelText.rect.height;
    for (final empty in const [
      'Премія за період з',
      'Премія за період по',
      'Не оподатковується ПДФО і ВЗ',
    ]) {
      final label = table.headerLabel(empty);
      expect(label.isCut, isFalse, reason: empty);
      expect(label.labelText.rect.height, greaterThan(oneLine), reason: empty);
    }
  });

  // «Опис товару» of a tax invoice is filled with the item name; two columns
  // with the same words that shared the width evenly would both be cut off.
  testWidgets('words that repeat the item of the row leave the width to it', (
    tester,
  ) async {
    const names = [
      'Кабель силовий мідний ВВГнг 3х2,5',
      'Розетка подвійна із заземленням',
    ];
    List<JsonMap> goods(String Function(String name) description) => [
      for (final (i, n) in names.indexed)
        {
          'item': sampleId(0x63, i),
          r'item$': n,
          'description': description(n),
          'qty': '10',
          'price': '125.00',
          'amount': '1250.00',
          'vat': '250.00',
          'total': '1500.00',
        },
    ];
    final own = await _tableOf(
      tester,
      'vat.tax_invoice',
      'goods',
      goods((n) => 'Товар $n за договором'),
    );
    final shared = own.headerCellRect('Номенклатура').width;
    final table = await _tableOf(
      tester,
      'vat.tax_invoice',
      'goods',
      goods((n) => n),
    );
    final item = table.headerCellRect('Номенклатура').width;
    final description = table.headerCellRect('Опис товару / послуги').width;
    expect(item, greaterThanOrEqualTo(shared));
    expect(item, greaterThan(description * 1.5));
  }, skip: tableLayoutOnly);

  // «Рядок» of the single tax return must not be as wide as «Зміст», or the
  // text of the lines gets cut off.
  testWidgets('the code of a line is as wide as it is, the line has the '
      'rest', (tester) async {
    final table = await _tableOf(
      tester,
      'fop.single_tax_legal_declaration',
      'rows',
      [
        for (final (code, label) in const [
          ('1', 'Дохід від реалізації продукції (товарів, робіт, послуг)'),
          ('2', 'Доходи майбутніх періодів, що включені до суми доходу'),
        ])
          {'code': code, 'lineNumber': code, 'label': label, 'value': '100.00'},
      ],
    );
    expect(
      table.headerCellRect('Рядок').width,
      lessThan(table.headerCellRect('Зміст').width / 3),
    );
    expect([
      for (final c in table.clippedTexts())
        if (c.place.endsWith('/field:label')) c,
    ], isEmpty);
  }, skip: tableLayoutOnly);
}
