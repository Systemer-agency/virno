// Proof, point 5: a catalog field the server marks `summary` characterizes an
// item: it becomes a column of the catalog's list and the detail of a row in
// the list under a reference field.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../harness_core/harness.dart';
import '../support/test_app.dart';
import 'proof_fixtures.dart';

/// «Сорт» with [summary] fields marked.
JsonMap _variety(Set<String> summary) => varietyMeta(
  fields: [
    fieldOf(
      'color',
      'Колір',
      'ENUM',
      enumValues: colors,
      summary: summary.contains('color'),
    ),
    fieldOf('region', 'Регіон', 'STRING', summary: summary.contains('region')),
    fieldOf('harvestYear', 'Рік урожаю', 'INT'),
  ],
);

Future<CatalogListHarness> _list(WidgetTester tester, JsonMap catalog) async {
  final app = await pumpApp(
    tester,
    proofRpc(catalog: catalog),
    location: AppRoutes.catalog(varietyType),
  );
  return app.catalogList;
}

/// Types [text] into the field «Сорт» of the act: the list under it opens.
Future<RefSuggestListHarness> _suggest(
  WidgetTester tester,
  JsonMap catalog,
  String text,
) async {
  final app = await pumpApp(
    tester,
    proofRpc(catalog: catalog),
    location: AppRoutes.document(actId),
  );
  await app.documentForm.field('variety').clear();
  await app.screen.keys.typeText(text);
  await app.screen.awaitRefSuggest();
  return app.screen.refSuggest('variety');
}

void main() {
  testWidgets('summary: a column of the list of the catalog', (tester) async {
    var list = await _list(tester, _variety({}));
    expect(list.title, 'Сорти');
    expect(list.table.columns, isNot(contains('Регіон')));

    list = await _list(tester, _variety({'region'}));
    expect(list.table.columns, contains('Регіон'));
    expect(list.table.columnTexts('Регіон'), [
      'Одеська',
      'Закарпатська',
      'Херсонська',
    ]);
    // A field without the mark is still not a column.
    expect(list.table.columns, isNot(contains('Рік урожаю')));
  });

  testWidgets('summary: the detail of a row of the list under a reference '
      'field', (tester) async {
    var suggest = await _suggest(tester, _variety({}), 'мер');
    expect(suggest.rows, ['Мерло']);
    expect(suggest.details.single, isNot(contains('Одеська')));

    suggest = await _suggest(tester, _variety({'region'}), 'мер');
    expect(suggest.rows, ['Мерло']);
    expect(suggest.details.single, contains('С-01'));
    expect(suggest.details.single, contains('Одеська'));
  });

  // Found by the proof and fixed in the core since.
  group('found by the proof', () {
    testWidgets('summary of a list field: the column and the detail show the '
        'label of the value', (tester) async {
      final list = await _list(tester, _variety({'color'}));
      expect(list.table.columnTexts('Колір'), ['Червоне', 'Біле', 'Червоне']);

      final suggest = await _suggest(tester, _variety({'color'}), 'мер');
      expect(suggest.details.single, contains('Червоне'));
      expect(suggest.details.single, isNot(contains('RED')));
    });
  });
}
