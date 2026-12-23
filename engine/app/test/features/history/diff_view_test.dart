// DiffView: fields «Було / Стало», added / removed / changed rows, computed
// totals, «Вміст не змінено».
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/features/history/diff_view.dart';
import 'package:oblik/features/history/history_models.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures_history.dart';
import 'diff_view_harness.dart';

Future<DiffViewHarness> _pump(WidgetTester tester, DiffResult diff) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(body: DiffView(diff: diff)),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester).first(DiffViewHarness.kind);
}

void main() {
  testWidgets('fields, rows and totals of a diff', (tester) async {
    final diff = await _pump(tester, DiffResult.fromJson(docDiffJson()));
    expect(diff.fields, isShown);
    expect(diff, showsText('Контрагент'));
    expect(diff, showsText('ТОВ «Альфа»'));
    expect(diff, showsText('ТОВ «Бета»'));
    expect(diff, showsText('Товари: додано 1, вилучено 1, змінено 1'));
    expect(diff.row('changed', 1), isShown);
    expect(diff, showsText('Ціна: 600,00 → 650,00'));
    expect(diff.row('added', 2), isShown);
    expect(diff, showsText('Номенклатура: Стіл письмовий; Кількість: 1,000'));
    expect(diff.row('removed', 2), isShown);
    expect(diff, showsText('+ рядок 2'));
    expect(diff, showsText('− рядок 2'));
    expect(diff, showsText('Разом (розраховано)'));
    expect(diff, showsTextContaining('за поточним станом'));
    expect(diff, showsTextContaining('Олег Петренко'));
  });

  testWidgets('a re-posting without changes says so', (tester) async {
    final diff = await _pump(
      tester,
      DiffResult.fromJson(docDiffJson(unchanged: true)),
    );
    expect(diff, showsText('Вміст не змінено (лише перепроведення)'));
    expect(diff.fields, isNotShown);
  });

  test('summary text of a version', () {
    final s = ChangeSummary.fromJsonOrNull({
      'fields': 2,
      'tables': {
        'goods': {'added': 1, 'removed': 0, 'changed': 1},
      },
    })!;
    expect(
      s.text(tableLabel: (t) => t == 'goods' ? 'Товари' : t),
      'змінено 2 поля; Товари: додано 1 рядок, змінено 1 рядок',
    );
    final named = ChangeSummary.fromJsonOrNull({
      'fields': ['Ціна', 'Контрагент'],
    })!;
    expect(named.text(), 'Ціна, Контрагент');
  });

  test('1005 data gives the author and both versions', () {
    final info = ConflictInfo.fromRpc(
      RpcException(
        code: RpcErrorCode.conflict,
        message: 'Поки ви редагували документ…, його змінено: Анна Коваль',
        data: conflictData,
      ),
    )!;
    expect(info.comparable, isTrue);
    expect(info.currentVersion, 4);
    expect(info.yourVersion, 3);
    expect(info.changedBy?.name, 'Анна Коваль');
    expect(info.authorShort, 'Анна Коваль');
    expect(
      ConflictInfo.fromRpc(
        const RpcException(code: RpcErrorCode.notFound, message: 'x'),
      ),
      isNull,
    );
  });
}
