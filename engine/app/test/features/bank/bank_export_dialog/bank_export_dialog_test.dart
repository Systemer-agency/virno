// Tests «Вивантаження платежів у клієнт-банк» (`cash.bankPayments.export`;
// scenario `cash/bank-payments-export-1c-format`): the account and the working
// period are filled in, «1С — Клієнт банку» is the default, the encoding is
// only for CSV, the file is saved and the message names it with the warnings of
// the server; the documents of a saved file are then marked exported
// (`cash.bankPayments.setExported`), never those of a file that was not saved.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/bank/bank_api.dart';
import 'package:oblik/features/bank/bank_export_dialog/bank_export_dialog.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import 'bank_export_dialog_harness.dart';

const _org = 'org-1';
const _account = '00000000-0000-0000-0000-0000000000a1';

/// «1CC» in base64 — the bytes the server sends.
const _content = 'MUND';

const _pay1 = '00000000-0000-0000-0000-0000000000b1';
const _pay2 = '00000000-0000-0000-0000-0000000000b2';

void main() {
  testWidgets('«1С — Клієнт банку» by default: the file is saved and the '
      'message names it with the warnings, whole', (tester) async {
    final rpc = FakeRpc()
      ..on(
        'cash.bankPayments.export',
        (_) => {
          'format': 'ONE_C',
          'encoding': 'windows-1251',
          'fileName': '1c_to_kl.txt',
          'content': _content,
          'text': '1CC',
          'documents': [
            {'document': _pay1},
            {'document': _pay2},
          ],
          'warnings': [
            {
              'field': '',
              'message': 'Списання № 1 від 15.01.2026: вже вивантажено',
              'code': 'cash.export_already_exported',
              'fix': {'kind': 'INFORMATIONAL'},
            },
            {
              'field': '',
              'message':
                  'Списання № 2 від 15.01.2026: не заповнено рахунок '
                  'отримувача (IBAN)',
              'code': 'cash.export_payee_iban_blank',
              'fix': {
                'kind': 'ACTION',
                'target': 'FIELD',
                'object': 'cash.bank_payment',
                'field': 'counterpartyIban',
                'how': 'Заповніть рахунок отримувача й вивантажте знову',
              },
            },
          ],
        },
      )
      ..on('cash.bankPayments.setExported', (p) => p['documents']);
    final saved = <String, List<int>>{};
    final answer = await openDialog<String>(
      tester,
      (c) => showBankExportDialog(
        c,
        org: _org,
        from: '2026-01-01',
        to: '2026-01-31',
        bankAccount: _account,
        bankAccountRepr: 'Поточний рахунок',
      ),
      rpc: rpc,
      overrides: [
        bankFileSaverProvider.overrideWithValue((
          name,
          bytes, {
          mimeType = '',
        }) async {
          saved[name] = bytes;
          return 'Файл збережено: $name';
        }),
      ],
    );
    final dialog = ScreenHarness(tester).first(BankExportDialogHarness.kind);
    expect(dialog.title, 'Вивантаження платежів у клієнт-банк');
    expect(dialog.visibleFields, ['bankAccount', 'from', 'to', 'format']);
    await dialog.keys.submit();
    expect(rpc.lastParams('cash.bankPayments.export'), {
      'org': _org,
      'bankAccount': _account,
      'from': '2026-01-01',
      'to': '2026-01-31',
      'format': 'ONE_C',
    });
    expect(saved['1c_to_kl.txt'], [0x31, 0x43, 0x43]);
    expect(rpc.lastParams('cash.bankPayments.setExported'), {
      'org': _org,
      'format': 'ONE_C',
      'documents': [_pay1, _pay2],
    });
    expect(
      answer.value,
      'Вивантажено платіжних інструкцій: 2. Файл збережено: 1c_to_kl.txt\n'
      'Списання № 1 від 15.01.2026: вже вивантажено\n'
      // The warning is shown whole, with what to do (`ServerNotice.line`).
      'Списання № 2 від 15.01.2026: не заповнено рахунок отримувача (IBAN). '
      'Заповніть рахунок отримувача й вивантажте знову.',
    );
  });

  testWidgets('CSV shows the encoding and sends it', (tester) async {
    final rpc = FakeRpc()
      ..on(
        'cash.bankPayments.export',
        (_) => {
          'fileName': 'payments.csv',
          'content': _content,
          'encoding': 'UTF-8',
          'documents': [
            {'document': _pay1},
          ],
          'warnings': <Object?>[],
        },
      )
      ..on('cash.bankPayments.setExported', (p) => p['documents']);
    final answer = await openDialog<String>(
      tester,
      (c) => showBankExportDialog(
        c,
        org: _org,
        from: '2026-01-01',
        to: '2026-01-31',
        bankAccount: _account,
        bankAccountRepr: 'Поточний рахунок',
      ),
      rpc: rpc,
      overrides: [
        bankFileSaverProvider.overrideWithValue(
          (name, bytes, {mimeType = ''}) async => 'Файл збережено: $name',
        ),
      ],
    );
    final dialog = ScreenHarness(tester).first(BankExportDialogHarness.kind);
    await dialog.field('format').choose('CSV за шаблоном банку');
    expect(dialog.visibleFields, contains('encoding'));
    await dialog.field('encoding').choose('UTF-8');
    await dialog.keys.submit();
    expect(rpc.lastParams('cash.bankPayments.export')['format'], 'CSV');
    expect(rpc.lastParams('cash.bankPayments.export')['encoding'], 'UTF-8');
    expect(
      answer.value,
      'Вивантажено платіжних інструкцій: 1. Файл збережено: payments.csv',
    );
  });

  testWidgets('a file that was not saved marks nothing', (tester) async {
    final rpc = FakeRpc()
      ..on(
        'cash.bankPayments.export',
        (_) => {
          'fileName': '1c_to_kl.txt',
          'content': _content,
          'encoding': 'windows-1251',
          'documents': [
            {'document': _pay1},
          ],
          'warnings': <Object?>[],
        },
      )
      ..on('cash.bankPayments.setExported', (p) => p['documents']);
    await openDialog<String>(
      tester,
      (c) => showBankExportDialog(
        c,
        org: _org,
        from: '2026-01-01',
        to: '2026-01-31',
        bankAccount: _account,
        bankAccountRepr: 'Поточний рахунок',
      ),
      rpc: rpc,
      overrides: [
        bankFileSaverProvider.overrideWithValue(
          (name, bytes, {mimeType = ''}) async =>
              throw StateError('Диск заповнено'),
        ),
      ],
    );
    final dialog = ScreenHarness(tester).first(BankExportDialogHarness.kind);
    await dialog.keys.submit();
    expect(rpc.count('cash.bankPayments.export'), 1);
    expect(rpc.count('cash.bankPayments.setExported'), 0);
  });
}
