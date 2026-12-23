// Tests a month's tax debt mark (п. 10 ч. 2 ст. 5 Закону № 1667-IX,
// `payroll.diiaCityTaxDebt.set`, scenario
// `payroll/diia-city-tax-debt-month-esv-only`): ticked, the mark is written
// with its ground; unticked, it is removed. Server errors appear under the
// fields.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/diia_city/diia_city_api.dart';
import 'package:oblik/features/diia_city/diia_city_tax_debt_dialog/diia_city_tax_debt_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import '../diia_city_fixtures.dart';
import 'diia_city_tax_debt_dialog_harness.dart';

Future<DialogAnswer<bool>> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  DiiaCityCompliance? record,
}) => openDialog<bool>(
  tester,
  (c) => showDiiaCityTaxDebtDialog(
    c,
    org: diiaOrgId,
    period: Period(2026, 11),
    record: record,
  ),
  rpc: rpc,
);

void main() {
  testWidgets('the mark and its ground go to payroll.diiaCityTaxDebt.set', (
    tester,
  ) async {
    final rpc = diiaRpc()..on('payroll.diiaCityTaxDebt.set', (_) => null);
    final answer = await _open(tester, rpc);
    final dialog = ScreenHarness(tester)
        .first(DiiaCityTaxDebtDialogHarness.kind);
    expect(dialog.title, 'Податковий борг: Листопад 2026');
    expect(dialog.field('taxDebt').isChecked, isTrue);
    await dialog.field('comment').enterText('Інтегрована картка платника');
    await dialog.keys.submit();
    expect(answer.value, isTrue);
    expect(rpc.lastParams('payroll.diiaCityTaxDebt.set'), {
      'org': diiaOrgId,
      'period': '2026-11',
      'taxDebt': true,
      'comment': 'Інтегрована картка платника',
    });
  });

  testWidgets('unticked — the mark of the month is removed', (tester) async {
    final rpc = diiaRpc()..on('payroll.diiaCityTaxDebt.set', (_) => null);
    final answer = await _open(
      tester,
      rpc,
      record: DiiaCityCompliance.fromJson(Period(2026, 11), const {
        'checked': false,
        'taxDebtMark': {'taxDebt': true, 'comment': 'Довідка ДПС'},
      }),
    );
    final dialog = ScreenHarness(tester)
        .first(DiiaCityTaxDebtDialogHarness.kind);
    expect(dialog.field('taxDebt').isChecked, isTrue);
    expect(dialog.field('comment').text, 'Довідка ДПС');
    await dialog.field('taxDebt').toggle();
    await dialog.saveButton.tap();
    expect(answer.value, isTrue);
    expect(rpc.lastParams('payroll.diiaCityTaxDebt.set'), {
      'org': diiaOrgId,
      'period': '2026-11',
      'clear': true,
    });
  });

  testWidgets('without the ground the error of the server stands under it', (
    tester,
  ) async {
    final rpc = diiaRpc()
      ..onError(
        'payroll.diiaCityTaxDebt.set',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилки',
          data: {
            'messages': [
              {
                'field': 'comment',
                'message':
                    'Вкажіть підставу: інтегрована картка платника, довідка '
                    'ДПС або інший документ',
              },
            ],
          },
        ),
      );
    final answer = await _open(tester, rpc);
    final dialog = ScreenHarness(tester)
        .first(DiiaCityTaxDebtDialogHarness.kind);
    await dialog.keys.submit();
    expect(answer.closed, isFalse);
    expect(dialog.field('comment').errorText, contains('інтегрована картка'));
  });
}
