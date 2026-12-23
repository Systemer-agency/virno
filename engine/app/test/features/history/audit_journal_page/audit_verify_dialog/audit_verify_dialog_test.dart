// Checks «Перевірити цілісність» in isolation: the dialog walks
// `audit.chain.check` portion by portion up to the head and reports how many
// operations it checked, where the chain is broken, or what failed.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/features/history/audit_journal_page/audit_verify_dialog/audit_verify_dialog.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/dialog_host.dart';
import '../../../../support/fake_rpc.dart';
import 'audit_verify_dialog_harness.dart';

Future<AuditVerifyDialogHarness> _open(WidgetTester tester, FakeRpc rpc) async {
  await openDialog<void>(
    tester,
    (c) => showAppDialog<void>(c, builder: (_) => const AuditVerifyDialog()),
    rpc: rpc,
  );
  return ScreenHarness(tester).first(AuditVerifyDialogHarness.kind);
}

void main() {
  test('«перевірено …» agrees the number of operations', () {
    expect(operationsText(1), '1 операцію');
    expect(operationsText(4), '4 операції');
    expect(operationsText(11), '11 операцій');
    expect(operationsText(21), '21 операцію');
    expect(operationsText(112), '112 операцій');
  });

  testWidgets('three portions add up to the operations checked', (
    tester,
  ) async {
    final rpc = FakeRpc()
      ..on(
        'audit.chain.check',
        (p) => switch (p['fromId']) {
          null => {'ok': true, 'checked': 1000, 'nextFromId': 1001},
          1001 => {'ok': true, 'checked': 1000, 'nextFromId': 2001},
          _ => {'ok': true, 'checked': 21, 'headId': 2021},
        },
      );
    final dialog = await _open(tester, rpc);
    expect(dialog.title, 'Цілісність журналу змін');
    expect(rpc.paramsOf('audit.chain.check'), [
      <String, Object?>{},
      {'fromId': 1001},
      {'fromId': 2001},
    ]);
    expect(dialog.ok.value, 'Журнал цілісний: перевірено 2021 операцію.');
    expect(dialog.broken, isNotShown);
  });

  testWidgets('a broken chain stops the walk and names the operation', (
    tester,
  ) async {
    final rpc = FakeRpc()
      ..on(
        'audit.chain.check',
        (p) => p['fromId'] == null
            ? {'ok': true, 'checked': 10, 'nextFromId': 11}
            : {
                'ok': false,
                'checked': 2,
                'broken': {'id': 12, 'reason': 'entries'},
              },
      );
    final dialog = await _open(tester, rpc);
    expect(rpc.count('audit.chain.check'), 2);
    expect(dialog.ok, isNotShown);
    expect(dialog.broken, showsTextContaining('операції № 12'));
    expect(dialog.broken, showsTextContaining('дані в базі не змінено'));
  });

  testWidgets('an error of the server is shown in the dialog', (tester) async {
    final rpc = FakeRpc()
      ..onError(
        'audit.chain.check',
        const RpcException(code: 1003, message: 'Недостатньо прав'),
      );
    final dialog = await _open(tester, rpc);
    expect(dialog.ok, isNotShown);
    expect(dialog, showsTextContaining('Недостатньо прав'));
  });
}
