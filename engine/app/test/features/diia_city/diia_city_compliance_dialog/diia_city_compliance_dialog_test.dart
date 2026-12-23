// Tests a month's manual record in the compliance register (data of Мінцифри,
// `payroll.diiaCityCompliance.set`, scenario
// `payroll/diia-city-eur-rate-first-day-and-manual`): the marks, the required
// basis, and Ctrl+Enter as «Записати».
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/diia_city/diia_city_api.dart';
import 'package:oblik/features/diia_city/diia_city_compliance_dialog/diia_city_compliance_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import '../diia_city_fixtures.dart';
import 'diia_city_compliance_dialog_harness.dart';

Future<DialogAnswer<bool>> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  DiiaCityCompliance? record,
}) => openDialog<bool>(
  tester,
  (c) => showDiiaCityComplianceDialog(
    c,
    org: diiaOrgId,
    period: Period(2026, 11),
    record: record,
  ),
  rpc: rpc,
);

void main() {
  testWidgets('the marks and the basis go to payroll.diiaCityCompliance.set', (
    tester,
  ) async {
    final rpc = diiaRpc()..on('payroll.diiaCityCompliance.set', (_) => null);
    final answer = await _open(tester, rpc);
    final dialog = ScreenHarness(tester)
        .first(DiiaCityComplianceDialogHarness.kind);
    expect(dialog.title, 'Відповідність вимогам вручну: Листопад 2026');
    expect(dialog.field('avgPayOk').isChecked, isTrue);
    await dialog.field('headcountOk').toggle();
    await dialog.field('comment').enterText('Лист Мінцифри від 05.12.2026');
    await dialog.keys.submit();
    expect(answer.value, isTrue);
    expect(rpc.lastParams('payroll.diiaCityCompliance.set'), {
      'org': diiaOrgId,
      'period': '2026-11',
      'avgPayOk': true,
      'headcountOk': false,
      'comment': 'Лист Мінцифри від 05.12.2026',
    });
  });

  testWidgets('without the basis the server is not called; its errors stand '
      'under the fields', (tester) async {
    final rpc = diiaRpc()
      ..onError(
        'payroll.diiaCityCompliance.set',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилки',
          data: {
            'messages': [
              {
                'field': 'comment',
                'message': 'Вкажіть підставу: дані Мінцифри або інший документ',
              },
            ],
          },
        ),
      );
    final answer = await _open(
      tester,
      rpc,
      record: DiiaCityCompliance.fromJson(Period(2026, 11), const {
        'avgPayOk': false,
        'headcountOk': true,
        'manual': true,
        'comment': '',
      }),
    );
    final dialog = ScreenHarness(tester)
        .first(DiiaCityComplianceDialogHarness.kind);
    expect(dialog.field('avgPayOk').isChecked, isFalse);
    await dialog.saveButton.tap();
    expect(answer.closed, isFalse);
    expect(rpc.count('payroll.diiaCityCompliance.set'), 0);
    // The form's own check of required fields uses the server's text.
    expect(dialog.field('comment').errorText, 'Не заповнено поле «Підстава»');

    await dialog.field('comment').enterText('Лист');
    await dialog.keys.submit();
    expect(answer.closed, isFalse);
    expect(dialog.field('comment').errorText, contains('дані Мінцифри'));
  });
}
