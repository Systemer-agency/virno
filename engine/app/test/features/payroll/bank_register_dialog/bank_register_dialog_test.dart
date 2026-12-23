// Checks «Реєстр зарплатного проєкту для банку» (`payroll.bankRegister.export`;
// scenario `payroll/bank-register-salary-project`): windows-1251 by default,
// UTF-8 if chosen; the file is saved and the message names the employees and
// the sum; a rejection from the server (an employee without a card account)
// stays in the dialog.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/payroll/bank_register_dialog/bank_register_dialog.dart';
import 'package:oblik/features/payroll/payroll_api.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import 'bank_register_dialog_harness.dart';

const _org = 'org-1';
const _doc = '00000000-0000-0000-0000-0000000000d1';

/// «Ном» in base64: the bytes the server sends.
const _content = '0J3QvtC8';

void main() {
  testWidgets('windows-1251 by default: the file is saved and the message '
      'names the employees and the sum', (tester) async {
    final rpc = FakeRpc()
      ..on(
        'payroll.bankRegister.export',
        (_) => {
          'encoding': 'windows-1251',
          'fileName': 'salary_register_2026-04-05_000001.csv',
          'content': _content,
          'text': 'Ном',
          'count': 2,
          'total': '18000.00',
          'lines': [<String, Object?>{}, <String, Object?>{}],
        },
      );
    final saved = <String, List<int>>{};
    final answer = await openDialog<String>(
      tester,
      (c) => showBankRegisterDialog(c, doc: _doc, org: _org),
      rpc: rpc,
      overrides: [
        payrollFileSaverProvider.overrideWithValue((
          name,
          bytes, {
          mimeType = '',
        }) async {
          saved[name] = bytes;
          return 'Файл збережено: $name';
        }),
      ],
    );
    final dialog = ScreenHarness(tester).first(BankRegisterDialogHarness.kind);
    expect(dialog.title, 'Реєстр зарплатного проєкту для банку');
    expect(dialog.visibleFields, ['encoding']);
    await dialog.keys.submit();
    expect(rpc.lastParams('payroll.bankRegister.export'), {
      'doc': _doc,
      'encoding': 'windows-1251',
    });
    expect(saved['salary_register_2026-04-05_000001.csv'], hasLength(6));
    expect(
      answer.value,
      'Реєстр зарплатного проєкту: працівників 2, разом 18 000,00 грн. '
      'Файл збережено: salary_register_2026-04-05_000001.csv',
    );
  });

  testWidgets('UTF-8 on choice', (tester) async {
    final rpc = FakeRpc()
      ..on(
        'payroll.bankRegister.export',
        (_) => {
          'encoding': 'UTF-8',
          'fileName': 'r.csv',
          'content': _content,
          'count': 1,
          'total': '100.00',
        },
      );
    await openDialog<String>(
      tester,
      (c) => showBankRegisterDialog(c, doc: _doc, org: _org),
      rpc: rpc,
      overrides: [
        payrollFileSaverProvider.overrideWithValue(
          (name, bytes, {mimeType = ''}) async => 'Файл збережено: $name',
        ),
      ],
    );
    final dialog = ScreenHarness(tester).first(BankRegisterDialogHarness.kind);
    await dialog.field('encoding').choose('UTF-8');
    await dialog.keys.submit();
    expect(rpc.lastParams('payroll.bankRegister.export')['encoding'], 'UTF-8');
  });

  testWidgets('an employee without a card account: the refusal stays in '
      'the dialog, nothing is saved', (tester) async {
    const refusal =
        'Не заповнено або хибний поточний рахунок (IBAN) у картці '
        'працівника: Сидоренко Сидір Сидорович.';
    final rpc = FakeRpc()
      ..on(
        'payroll.bankRegister.export',
        (_) => throw const RpcException(code: 1006, message: refusal),
      );
    var saves = 0;
    final answer = await openDialog<String>(
      tester,
      (c) => showBankRegisterDialog(c, doc: _doc, org: _org),
      rpc: rpc,
      overrides: [
        payrollFileSaverProvider.overrideWithValue((
          name,
          bytes, {
          mimeType = '',
        }) async {
          saves++;
          return '';
        }),
      ],
    );
    final dialog = ScreenHarness(tester).first(BankRegisterDialogHarness.kind);
    await dialog.keys.submit();
    expect(answer.closed, isFalse);
    expect(dialog.banner.message, refusal);
    expect(saves, 0);
  });
}
