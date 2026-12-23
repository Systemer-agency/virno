// Proof, points 1 and 2: a document type that no module has gets a form with a
// field of every kind, and a group the server assigns to a field (`facet`) is a
// titled group on the form, without a line of client code for the type.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../harness_core/harness.dart';
import '../support/test_app.dart';
import 'proof_fixtures.dart';

Future<DocumentFormHarness> _openAct(WidgetTester tester, JsonMap meta) async {
  final app = await pumpApp(
    tester,
    proofRpc(meta: meta),
    location: AppRoutes.document(actId),
  );
  return app.documentForm;
}

/// The act header with [facets] assigned to some of its fields.
List<JsonMap> _headerWith(Map<String, String> facets) => [
  for (final f in tastingHeader()) {...f, 'facet': ?facets[f['name']]},
];

void main() {
  testWidgets('a new document type with fields of every kind is a form', (
    tester,
  ) async {
    final form = await _openAct(tester, tastingMeta());
    expect(form.title, 'Акт дегустації');
    expect(form.subtitle, startsWith('АД-000007 від 15.03.2026'));

    // Every field of the model, labelled by the model, showing its value
    // formatted by its kind.
    final shown = <String, (String, String)>{
      for (final name in [
        'variety',
        'tastedOn',
        'harvest',
        'taster',
        'impression',
        'samples',
        'acidity',
        'fee',
        'volume',
        'bottlePrice',
        'rate',
        'verdict',
        'account',
      ])
        name: (form.field(name).label, form.field(name).text),
    };
    expect(shown, {
      'variety': ('Сорт *', 'Мерло'),
      'tastedOn': ('Дата дегустації', '14.03.2026'),
      'harvest': ('Урожай', '09.2025'),
      'taster': ('Дегустатор', 'Ірина Дегустаторенко'),
      'impression': ('Враження', 'Ягідний букет'),
      'samples': ('Кількість зразків', '6'),
      'acidity': ('Кислотність', '5,8'),
      'fee': ('Вартість дегустації', '1 440,00'),
      'volume': ('Обʼєм', '4,500'),
      'bottlePrice': ('Ціна пляшки', '320,5000'),
      'rate': ('Курс', '41,2500'),
      'verdict': ('Оцінка', 'Добре'),
      'account': ('Рахунок витрат', '949'),
    });
    final blind = form.field('blind');
    expect((blind.isChecked, blind.checkbox.label), (true, 'Наосліп'));

    // The editor of each kind: a list of options, a picker, a calendar.
    expect(form.field('verdict').dropdown.options, [
      '—',
      'Відмінно',
      'Добре',
      'Незадовільно',
    ]);
    expect(form.field('variety').chooseButton, isShown);
    expect(form.field('tastedOn').calendarButton, isShown);

    // The table parts of the model are tabs with their columns and rows.
    expect(form.tableTab('marks').text, 'Оцінки комісії (3)');
    expect(form.tableTab('costs').text, 'Витрати (2)');
    final marks = form.table('marks');
    expect(marks.columns, ['Сорт *', 'Критерій', 'Бал']);
    expect(marks.columnTexts('Сорт *'), ['Мерло', 'Мерло', 'Рислінг']);
    expect(marks.columnTexts('Критерій'), ['Аромат', 'Смак', 'Аромат']);
    await form.showTable('costs');
    expect(form.table('costs').columns, ['Стаття *', 'Сума *']);

    // The commands of the type are its buttons: «Провести ▾» with
    // «Записати» in its menu.
    expect(form.postButton.label, 'Провести');
    final menu = await form.openMainMenu();
    expect(menu.labels, contains(startsWith('Записати')));
  });

  testWidgets('a field given a group is shown in a group with that title', (
    tester,
  ) async {
    // Without groups, the fields are in one untitled group.
    var form = await _openAct(tester, tastingMeta());
    var grid = form.first(FormBuilderHarness.kind).grid;
    expect(grid.groupTitles.expand((c) => c), isNot(contains('Зразок')));

    // The server groups the fields of the sample and of the price.
    form = await _openAct(
      tester,
      tastingMeta(
        header: _headerWith({
          'variety': 'Зразок',
          'harvest': 'Зразок',
          'volume': 'Зразок',
          'fee': 'Вартість',
          'bottlePrice': 'Вартість',
          'rate': 'Вартість',
        }),
      ),
    );
    grid = form.first(FormBuilderHarness.kind).grid;
    final titles = grid.groupTitles.expand((c) => c).toList();
    expect(titles, containsAll(['Зразок', 'Вартість']));
    expect(grid.rowsOf('Зразок').expand((r) => r), [
      'variety',
      'harvest',
      'volume',
    ]);
    expect(grid.rowsOf('Вартість').expand((r) => r), [
      'fee',
      'bottlePrice',
      'rate',
    ]);
    expect(grid.title('Зразок'), showsText('Зразок'));
    expect(grid.title('Вартість'), showsText('Вартість'));
    // The group's fields are the same editors with their values.
    expect(form.field('bottlePrice').text, '320,5000');
  });
}
