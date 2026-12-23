// Checks «Порівняння редакцій» of a list (`NormCompareDialog`): the rows the
// server says the redaction added, removed and changed; a changed cell shows
// «було → стало».
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/features/settings/settings_api.dart';
import 'package:oblik/features/settings/settings_page/norms_view/norm_compare_dialog/norm_compare_dialog.dart';

import '../../../../../harness_core/harness.dart';
import '../../../../../support/dialog_host.dart';
import '../../../../../support/fake_rpc.dart';
import '../../../settings_fixtures.dart';
import 'norm_compare_dialog_harness.dart';

Future<NormCompareDialogHarness> _open(WidgetTester tester, FakeRpc rpc) async {
  final version = NormVersion.fromJson(normVersions['vat_rates']![1]);
  await openDialog<void>(
    tester,
    (c) => showAppDialog<void>(
      c,
      builder: (_) => NormCompareDialog(version: version),
    ),
    rpc: rpc,
  );
  return ScreenHarness(tester).first(NormCompareDialogHarness.kind);
}

void main() {
  group('NormCompareDialog', () {
    testWidgets('added, removed and changed rows with the changed cells', (
      tester,
    ) async {
      final rpc = settingsRpc();
      final dialog = await _open(tester, rpc);
      expect(dialog.title, 'Порівняння редакцій з 01.03.2021');
      expect(dialog.table.columns, [
        'Зміна',
        'Код графи',
        'Відсоток',
        'Основна',
      ]);
      expect(dialog.table.columnTexts('Код графи'), ['14', '7']);
      expect(dialog.table.columnTexts('Відсоток'), ['14', '7']);
      expect(dialog.table.columnTexts('Основна'), ['ні', 'ні → так']);
      expect(dialog, showsTextContaining('додано 1, прибрано 0, змінено 1'));
    });

    testWidgets('the first redaction: every row is added', (tester) async {
      final rpc = settingsRpc()
        ..onValue('norms.versions.diff', <String, Object?>{
          ...vatRatesDiff,
          'before': null,
          'added': [
            {'code': '20', 'percent': 20, 'standard': true},
          ],
          'changed': <JsonMap>[],
          'unchanged': 0,
        });
      final dialog = await _open(tester, rpc);
      expect(dialog.summary, 'Перша редакція: усі рядки додано.');
      expect(dialog.table.columnTexts('Зміна'), ['Додано']);
      expect(dialog, showsText('Перша редакція: усі рядки додано.'));
    });
  });
}
