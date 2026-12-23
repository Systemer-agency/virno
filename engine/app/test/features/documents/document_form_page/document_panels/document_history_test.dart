// Document history in the form: the versions with their authors, the hidden
// re-postings, comparing, restoring, the conflict dialog and the strip «Цей
// документ змінено: …».
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/fixtures_auth.dart';
import '../../../../support/fixtures_history.dart';
import '../../../../support/test_app.dart';
import '../../../history/compare_dialog/compare_dialog_harness.dart';
import '../../../history/conflict_dialog/conflict_dialog_harness.dart';
import 'document_history_harness.dart';

/// The form holds version 5 (Анна saved after the re-posting).
final _versions = <JsonMap>[
  ...historyVersionsJson,
  {
    'version': 5,
    'action': 'SAVE',
    'actionLabel': 'Записано',
    'status': 'POSTED',
    'changedAt': '2026-04-01T10:00:00Z',
    'user': {'id': annaId, 'name': 'Анна Коваль'},
    'summary': {'fields': 1},
  },
];

FakeRpc _rpc({int version = 5}) => standardRpc()
  ..onValue('doc.get', {...invoiceJson(status: 'POSTED'), 'version': version})
  ..onValue('doc.movements.get', movementsJson)
  ..onValue('links.get', relatedJson)
  ..onValue('doc.version.list', _versions)
  ..onValue('doc.version.get', invoiceJson())
  ..onValue('doc.version.diff', docDiffJson())
  ..on('doc.save', (p) {
    final doc = recalcInvoice(asJsonMap(p['doc']));
    return {...doc, 'version': ((doc['version'] as int?) ?? 0) + 1};
  });

/// Changes «Кількість» of the first goods row to 7 («7⏎» in one frame).
Future<void> _typeQty7(DocumentFormHarness form) async {
  final goods = form.table('goods');
  expect(goods.cell(0, 'Кількість').text, '2,000');
  await goods.select(0, 'Кількість');
  await form.keys.send(LogicalKeyboardKey.digit7);
  await form.keys.enter();
}

void main() {
  testWidgets('versions show the user and the changes; re-postings '
      'without changes are hidden until asked', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final versions = await app.documentForm.openVersions();
    expect(app.screen, showsText('Користувач'));
    expect(app.screen, showsText('Олег Петренко', times: 2));
    expect(
      app.screen,
      showsText('Ціна; Товари: додано 1 рядок, змінено 1 рядок'),
    );
    expect(app.screen, hidesText('Перепроведено (без змін)'));
    expect(app.screen, hidesText('Система'));

    await versions.hideUnchanged.toggle();
    expect(app.screen, showsText('Перепроведено (без змін)'));
    expect(app.screen, showsText('Система'));
  });

  testWidgets('«Відновити» is disabled for the current version; compare and '
      'restore an older one', (tester) async {
    final rpc = _rpc()
      ..on(
        'doc.version.restore',
        (p) => {...invoiceJson(status: 'POSTED'), 'version': 6},
      );
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final versions = await app.documentForm.openVersions();

    // The newest (current) version is selected first.
    expect(versions.restoreButton.isEnabled, isFalse);

    await versions.selectVersion(
      'Ціна; Товари: додано 1 рядок, змінено 1 рядок',
    );
    expect(versions.restoreButton.isEnabled, isTrue);

    await versions.compareWithCurrent();
    final compare = app.screen.compareDialog;
    expect(compare, isShown);
    expect(rpc.lastParams('doc.version.diff'), {'id': invoiceId, 'from': 2});
    expect(app.screen, showsText('ТОВ «Бета»'));
    await compare.closeCompare();

    await versions.restore();
    final confirm = app.screen.restoreDialog;
    expect(confirm, isShown);
    expect(app.screen, showsTextContaining('нову версію 6'));
    expect(app.screen, showsTextContaining('перепроведено'));
    await confirm.confirm();
    expect(rpc.lastParams('doc.version.restore'), {
      'id': invoiceId,
      'version': 2,
      'expectedVersion': 5,
    });
    expect(app.screen, showsTextContaining('нова версія 6'));
  });

  testWidgets('a version opens read-only with «Що змінилося»', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final versions = await app.documentForm.openVersions();
    await versions.selectVersion(
      'Ціна; Товари: додано 1 рядок, змінено 1 рядок',
    );
    await app.screen.keys.enter();
    final snapshot = app.screen.first(VersionSnapshotDialogHarness.kind);
    expect(snapshot, isShown);
    expect(app.screen, showsTextContaining('Олег Петренко (лише перегляд)'));
    await snapshot.showDiff();
    expect(rpc.lastParams('doc.version.diff'), {
      'id': invoiceId,
      'from': 1,
      'to': 2,
    });
    expect(app.screen, showsText('Ціна: 600,00 → 650,00'));
  });

  testWidgets('1005 opens the conflict dialog; «Порівняти» asks both '
      'diffs, «Повернутися» keeps the form, «Оновити» reloads it', (
    tester,
  ) async {
    final rpc = _rpc(version: 3)
      ..onError(
        'doc.save',
        RpcException(
          code: RpcErrorCode.conflict,
          message:
              'Поки ви редагували документ «Реалізація товарів і послуг '
              'РН-000012 від 15.03.2026», його змінено: Анна Коваль, 10:42 '
              '(версія 4, у вашій формі — 3). Ваші зміни ще не записано.',
          data: conflictData,
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    await _typeQty7(form);
    await form.save();

    final conflict = app.screen.conflictDialog;
    expect(conflict, isShown);
    expect(app.screen, showsText('Документ змінив інший користувач'));
    expect(conflict, showsTextContaining('змінено: Анна Коваль'));

    rpc.clearCalls();
    await conflict.compare();
    expect(app.screen, showsText('Що змінив(-ла) Анна Коваль'));
    expect(rpc.paramsOf('doc.version.diff').first, {
      'id': invoiceId,
      'from': 3,
      'to': 4,
    });
    final compare = app.screen.compareDialog;
    await compare.showMine();
    final mine = rpc.paramsOf('doc.version.diff').last;
    expect(mine['from'], 3);
    final goods = asJsonList(
      asJsonMap(asJsonMap(mine['doc'])['tables'])['goods'],
    );
    expect(asJsonMap(goods.single)['qty'], '7.000');
    expect(rpc.count('doc.version.diff'), 2);
    await compare.closeCompare();

    await conflict.back();
    expect(conflict, isNotShown);
    expect(app.screen, showsText('Реалізація товарів і послуг *'));

    await form.save();
    rpc
      ..clearCalls()
      ..onValue('doc.get', {...invoiceJson(status: 'POSTED'), 'version': 4});
    await app.screen.conflictDialog.reload();
    expect(rpc.count('doc.get'), 1);
    expect(app.screen, hidesText('Реалізація товарів і послуг *'));
  });

  testWidgets('a change by another user while the form is dirty shows '
      'who changed it, with «Порівняти» and «Оновити»', (tester) async {
    final rpc = _rpc(version: 3);
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    await _typeQty7(form);

    rpc.onValue('doc.get', {...invoiceJson(status: 'POSTED'), 'version': 4});
    app.feed.push({
      'entity': 'DOCUMENT',
      'id': invoiceId,
      'action': 'SAVE',
      'by': {'userId': annaId, 'name': 'Анна Коваль'},
    });
    await tester.pumpAndSettle();
    expect(form.staleNote, isShown);
    expect(
      app.screen,
      showsTextContaining('Цей документ змінено: Анна Коваль'),
    );
    expect(form.staleCompareButton, isShown);

    await form.staleCompareButton.tap();
    expect(app.screen.conflictDialog, isShown);
    await app.screen.conflictDialog.back();
    expect(app.screen, showsText('Реалізація товарів і послуг *'));
  });
}
