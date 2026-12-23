// Checks the editor of one catalog table row in isolation (a change of the
// military records in the personal file): the table's fields, the required ones
// checked before «Готово», and the row returned as entered.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/hr/personal_file_page/catalog_row_dialog/catalog_row_dialog.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/dialog_host.dart';
import '../../../../support/fixtures_hr.dart';
import 'catalog_row_dialog_harness.dart';

TableMeta get _military =>
    TableMeta.fromJson(asJsonMap((personCatalogType['tables']! as List).first));

Future<DialogAnswer<JsonMap>> _open(WidgetTester tester, JsonMap row) =>
    openDialog<JsonMap>(
      tester,
      (c) => showCatalogRowDialog(
        c,
        title: 'Військовий облік: нова зміна',
        table: _military,
        row: row,
      ),
    );

void main() {
  testWidgets('a required field is checked before «Готово»', (tester) async {
    final answer = await _open(tester, {'from': '2026-03-20'});
    final dialog = ScreenHarness(tester).first(CatalogRowDialogHarness.kind);
    expect(dialog.title, 'Військовий облік: нова зміна');
    expect(dialog.field('from'), showsText('20.03.2026'));

    await dialog.okButton.tap();
    expect(answer.closed, isFalse);
    expect(dialog, showsText('Не заповнено поле «Категорія обліку»'));
    expect(dialog, isNot(showsText('Не заповнено поле «Діє з»')));
  });

  testWidgets('the row comes back as entered (Ctrl+Enter)', (tester) async {
    final answer = await _open(tester, {
      'from': '2026-03-20',
      'category': 'LIABLE',
      'vos': '100500',
    });
    final dialog = ScreenHarness(tester).first(CatalogRowDialogHarness.kind);
    await dialog.field('rank').enterText('старший солдат');
    await dialog.keys.submit();
    expect(answer.value, {
      'from': '2026-03-20',
      'category': 'LIABLE',
      'vos': '100500',
      'rank': 'старший солдат',
    });
  });
}
