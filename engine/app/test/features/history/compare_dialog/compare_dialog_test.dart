// Checks «Порівняти…» in isolation: a single diff has no tabs, several diffs
// are in tabs switched by the tab bar; «Закрити» closes the dialog.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/features/history/compare_dialog/compare_dialog.dart';
import 'package:oblik/features/history/history_models.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fixtures_history.dart';
import 'compare_dialog_harness.dart';

Future<DialogAnswer<void>> _open(WidgetTester tester, List<CompareTab> tabs) =>
    openDialog<void>(
      tester,
      (c) => showAppDialog<void>(
        c,
        builder: (_) =>
            VersionCompareDialog(title: 'Порівняння версій 2 і 3', tabs: tabs),
      ),
    );

void main() {
  testWidgets('one diff: no tabs, «Закрити» closes', (tester) async {
    final answer = await _open(tester, [
      CompareTab(
        label: 'Версії 2 → 3',
        load: () async => DiffResult.fromJson(docDiffJson()),
      ),
    ]);
    final compare = ScreenHarness(tester).compareDialog;
    expect(compare.title, 'Порівняння версій 2 і 3');
    expect(compare.tabs, isNotShown);
    expect(compare.diff, showsText('Разом (розраховано)'));
    await compare.closeCompare();
    expect(answer.closed, isTrue);
  });

  testWidgets('two diffs in tabs, each loaded in its own tab', (tester) async {
    await _open(tester, [
      CompareTab(
        key: const Key('conflict-theirs'),
        label: 'Що змінив(-ла) Анна Коваль',
        load: () async => DiffResult.fromJson(docDiffJson()),
      ),
      CompareTab(
        key: const Key('conflict-mine'),
        label: 'Мої незаписані зміни',
        load: () async => DiffResult.fromJson(docDiffJson(unchanged: true)),
      ),
    ]);
    final compare = ScreenHarness(tester)
        .first(VersionCompareDialogHarness.kind);
    expect(compare.tabs, isShown);
    expect(compare.diff, showsText('ТОВ «Альфа»'));
    await compare.showMine();
    expect(compare.diff, showsText('Вміст не змінено (лише перепроведення)'));
    await compare.showTheirs();
    expect(compare.diff, showsText('ТОВ «Альфа»'));
  });
}
