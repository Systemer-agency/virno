// Checks the version conflict dialog in isolation (1005 on saving): the
// server's message, «Порівняти» with the two diffs, «Оновити» and «Повернутися
// до форми».
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/features/history/conflict_dialog/conflict_dialog.dart';
import 'package:oblik/features/history/history_models.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fixtures_history.dart';
import '../compare_dialog/compare_dialog_harness.dart';
import 'conflict_dialog_harness.dart';

const _message = 'Поки ви редагували документ, його змінено: Анна Коваль';

ConflictInfo _info({bool withData = true}) => ConflictInfo.fromRpc(
  RpcException(
    code: RpcErrorCode.conflict,
    message: _message,
    data: withData ? conflictData : null,
  ),
)!;

Future<DialogAnswer<ConflictChoice>> _open(
  WidgetTester tester,
  ConflictInfo info, {
  bool catalog = false,
}) => openDialog<ConflictChoice>(
  tester,
  (c) => showAppDialog<ConflictChoice>(
    c,
    builder: (_) => ConflictDialog(
      info: info,
      objectTitle: 'Видаткова накладна РН-000012',
      catalog: catalog,
      theirs: () async => DiffResult.fromJson(docDiffJson()),
      mine: () async => DiffResult.fromJson(docDiffJson(unchanged: true)),
    ),
  ),
);

void main() {
  testWidgets('«Порівняти» opens both diffs; «Оновити» answers reload', (
    tester,
  ) async {
    final answer = await _open(tester, _info());
    final dialog = ScreenHarness(tester).first(ConflictDialogHarness.kind);
    expect(dialog.title, 'Документ змінив інший користувач');
    expect(dialog.message.value, _message);

    await dialog.compare();
    final compare = ScreenHarness(tester)
        .last(VersionCompareDialogHarness.kind);
    expect(compare.title, 'Порівняння: Видаткова накладна РН-000012');
    expect(
      compare.tab(const Key('conflict-theirs')),
      showsTextContaining('Анна Коваль'),
    );
    expect(compare.diff, showsText('ТОВ «Бета»'));
    await compare.showMine();
    expect(compare.diff, showsText('Вміст не змінено (лише перепроведення)'));
    await compare.closeCompare();
    expect(
      ScreenHarness(tester).first(VersionCompareDialogHarness.kind),
      isNotShown,
    );

    await dialog.reload();
    expect(answer.value, ConflictChoice.reload);
  });

  testWidgets('without the versions there is nothing to compare; «Повернутися '
      'до форми» answers back', (tester) async {
    final answer = await _open(tester, _info(withData: false), catalog: true);
    final dialog = ScreenHarness(tester).first(ConflictDialogHarness.kind);
    expect(dialog.title, 'Елемент змінив інший користувач');
    expect(dialog.compareButton, isNotShown);
    await dialog.back();
    expect(answer.value, ConflictChoice.back);
  });
}
