// Tests the ЄРПН dialogs on their own: the explanation of a suspended tax
// invoice (Порядок зупинення реєстрації ПН/РК, постанова КМУ № 1165,
// unverified), the registration result with the delay and the penalty of
// ст. 120¹ ПКУ, the receipts, a batch, the result of forming the invoices and
// the posting of drafts before sending.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/vat/erpn_dialogs/erpn_dialogs.dart';
import 'package:oblik/features/vat/vat_models.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import 'erpn_dialogs_harness.dart';

ScreenHarness _screen(WidgetTester tester) => ScreenHarness(tester);

void main() {
  test('an explanation requires a meaningful text', () {
    expect(validateExplanation('   '), 'Опишіть господарську операцію');
    expect(validateExplanation('Поставка меблів'), isNotNull);
    expect(validateExplanation('Поставка меблів за договором 7'), isNull);
  });

  testWidgets('the explanation: a short text is refused, the trimmed text '
      'is the answer', (tester) async {
    final answer = await openDialog<String>(
      tester,
      (c) => showExplainDialog(
        c,
        number: '12',
        reason: 'Невідповідність критеріям ризиковості',
      ),
    );
    final dialog = _screen(tester).explainDialog;
    expect(dialog.title, 'Пояснення до зупиненої ПН 12');
    expect(dialog, showsText('Невідповідність критеріям ризиковості'));

    await dialog.textField.enterText('Поставка');
    await dialog.sendButton.tap();
    expect(answer.closed, isFalse);
    expect(
      dialog.textField.errorText,
      'Пояснення занадто коротке (щонайменше 20 символів)',
    );

    await dialog.textField.enterText('  Поставка меблів за договором № 7  ');
    expect(dialog.textField.errorText, isNull);
    await dialog.submit();
    expect(answer.value, 'Поставка меблів за договором № 7');
  });

  testWidgets('a suspended registration: the delay, the penalty and '
      '«Надати пояснення»', (tester) async {
    final answer = await openDialog<bool>(
      tester,
      (c) => showSubmitResultDialog(
        c,
        number: '12',
        result: ErpnSubmitResult.fromJson(const {
          'status': 'SUSPENDED',
          'reason': 'Зупинено: ризикова операція',
          'deadline': '2026-03-17',
          'daysLate': 3,
          'penalty': '120.00',
        }),
      ),
    );
    final dialog = _screen(tester).submitResultDialog;
    expect(dialog.title, 'ПН 12: результат реєстрації');
    expect(dialog.facts.value('Граничний строк реєстрації'), '17.03.2026');
    expect(dialog.facts.value('Запізнення'), '3 дн.');
    expect(dialog.facts.value('Штраф (ст. 120¹ ПКУ)'), '120,00 грн');
    expect(dialog.notices.single, startsWith('Реєстрацію зупинено.'));

    await dialog.explainButton.tap();
    expect(answer.value, isTrue);
  });

  testWidgets('a late consolidated invoice on the excess of the tax base: both '
      'penalties', (tester) async {
    await openDialog<bool>(
      tester,
      (c) => showSubmitResultDialog(
        c,
        number: '15',
        result: ErpnSubmitResult.fromJson(const {
          'status': 'REGISTERED',
          'deadline': '2027-01-18',
          'daysLate': 21,
          'penalty': '1020.00',
          'penaltyByScale': '5000.00',
        }),
      ),
    );
    final facts = _screen(tester).submitResultDialog.facts;
    expect(facts.value('Штраф (ст. 120¹ ПКУ)'), '1\u00a0020,00 грн');
    expect(facts.value('Штраф за шкалою від суми ПДВ'), '5\u00a0000,00 грн');
  });

  testWidgets('a registration refused for the limit of СЕА ПДВ: the '
      'shortage, no explanation', (tester) async {
    final answer = await openDialog<bool>(
      tester,
      (c) => showSubmitResultDialog(
        c,
        number: '13',
        result: ErpnSubmitResult.fromJson(const {
          'status': 'REJECTED',
          'deadline': '2026-03-17',
          'seaShortage': '2400.00',
        }),
      ),
    );
    final dialog = _screen(tester).submitResultDialog;
    expect(dialog.facts.value('Запізнення'), 'немає');
    expect(
      dialog.facts.value('Не вистачає ліміту СЕА ПДВ'),
      contains('400,00'),
    );
    expect(dialog.explainButton, isNotShown);
    expect(
      dialog.notices.single,
      contains('Поповніть електронний рахунок у СЕА ПДВ'),
    );
    await dialog.close();
    expect(answer.value, isFalse);
  });

  testWidgets('a late registration: the warning of the call with what to '
      'do', (tester) async {
    await openDialog<bool>(
      tester,
      (c) => showSubmitResultDialog(
        c,
        number: '14',
        result: ErpnSubmitResult.fromJson(const {
          'status': 'REGISTERED',
          'deadline': '2026-03-17',
          'daysLate': 3,
          'penalty': '120.00',
          'warnings': [
            {
              'field': '',
              'code': 'vat.erpn_registered_late',
              'message': 'ПН 14 зареєстровано із запізненням на 3 дні.',
              'fix': {
                'kind': 'ACTION',
                'target': 'REPORT',
                'code': 'vat_penalties',
                'how': 'Сплатіть штраф за ст. 120¹ ПКУ.',
              },
            },
          ],
        }),
      ),
    );
    final warnings = _screen(tester).submitResultDialog.warnings;
    expect(warnings.codes, ['vat.erpn_registered_late']);
    expect(warnings.banners.single.details, [
      'Сплатіть штраф за ст. 120¹ ПКУ.',
    ]);
  });

  testWidgets('the receipts of ЄРПН, oldest first; none yet', (tester) async {
    await openDialog<void>(
      tester,
      (c) => showErpnHistoryDialog(
        c,
        title: 'ПН 12 від 15.03.2026',
        receipts: [
          ErpnReceipt.fromJson(const {
            'date': '2026-03-16',
            'action': 'SUBMIT',
            'status': 'SUSPENDED',
            'reason': 'ризикова операція',
          }),
          ErpnReceipt.fromJson(const {
            'date': '2026-03-18',
            'action': 'EXPLAIN',
            'status': 'REGISTERED',
          }),
        ],
      ),
    );
    final dialog = _screen(tester).erpnHistoryDialog;
    expect(dialog.title, 'Квитанції ЄРПН: ПН 12 від 15.03.2026');
    expect(dialog.receipt(0), showsText('Подання на реєстрацію: Зупинено'));
    expect(dialog.receipt(0), showsText('ризикова операція'));
    expect(dialog.receipt(1), showsText('Розгляд пояснення: Зареєстровано'));
    await dialog.close();

    await openDialog<void>(
      tester,
      (c) => showErpnHistoryDialog(c, title: 'ПН 13', receipts: const []),
    );
    expect(
      _screen(tester).erpnHistoryDialog,
      showsText('Документ ще не подавали до ЄРПН.'),
    );
  });

  testWidgets('a batch: the counters by status and the failures', (
    tester,
  ) async {
    final outcome = BatchSubmitOutcome()
      ..results['12'] = ErpnSubmitResult.fromJson(const {
        'status': 'REGISTERED',
      })
      ..results['13'] = ErpnSubmitResult.fromJson(const {
        'status': 'SUSPENDED',
        'warnings': [
          {
            'field': '',
            'code': 'vat.adjustment_invoice_unregistered',
            'message': 'ПН до РК 13 ще не зареєстровано.',
          },
        ],
      })
      ..errors['14'] = 'Не заповнено код УКТЗЕД';
    await openDialog<void>(tester, (c) => showBatchSubmitDialog(c, outcome));
    final dialog = _screen(tester).batchSubmitDialog;
    expect(dialog.counts.values, {
      'Надіслано': '2',
      'Зареєстровано': '1',
      'Зупинено': '1',
    });
    expect(dialog.errors.message, 'Не вдалося надіслати:');
    expect(dialog.errors, showsText('• 14: Не заповнено код УКТЗЕД'));
    // A warning from one document's call stays with that document.
    expect(dialog.warningsOf('13').messages, [
      'ПН до РК 13 ще не зареєстровано.',
    ]);
    expect(dialog.warningsOf('12').exists, isFalse);
  });

  testWidgets('the result of the forming: «Відкрити» answers the invoice', (
    tester,
  ) async {
    final answer = await openDialog<Document>(
      tester,
      (c) => showGenerateResultDialog(
        c,
        periodLabel: 'березень 2026',
        result: GenerateResult.fromJson(const {
          'created': [
            {
              'id': 'pn-1',
              'type': 'vat.tax_invoice',
              'number': 'ПН-000012',
              'date': '2026-03-15',
              'header': {r'counterparty$': 'ТОВ «Альфа»'},
              'totals': {'total': '1200.00', 'vat': '200.00'},
              'signedTotal': '1200.00',
              'signedVat': '200.00',
            },
          ],
          'skipped': [
            {r'document$': 'РН-000007', 'reason': 'ПН уже складено'},
          ],
        }),
      ),
    );
    final dialog = _screen(tester).generateResultDialog;
    expect(dialog.title, 'Формування ПН: березень 2026');
    expect(dialog, showsText('Створено податкових накладних: 1'));
    expect(dialog.created('pn-1'), showsText('ПН-000012 від 15.03.2026'));
    expect(
      dialog,
      showsTextContaining('Документи створено чернетками: перевірте їх.'),
    );
    expect(dialog, showsText('• РН-000007: ПН уже складено'));

    await dialog.openButton('pn-1').tap();
    expect(answer.value?.id, 'pn-1');
  });

  testWidgets('the warnings of the forming reach the accountant: what is '
      'wrong, why and what to do', (tester) async {
    await openDialog<Document>(
      tester,
      (c) => showGenerateResultDialog(
        c,
        periodLabel: 'березень 2026',
        result: GenerateResult.fromJson(const {
          'created': [
            {
              'id': 'pn-2',
              'type': 'vat.tax_invoice',
              'number': 'ПН-000013',
              'date': '2026-03-10',
              'header': {r'counterparty$': 'ТОВ «Бета»'},
              'totals': {'total': '600.00', 'vat': '100.00'},
            },
          ],
          'skipped': <Object?>[],
          'warnings': [
            {
              'field': '',
              'code': 'vat.generated_without_goods',
              'message': 'ПН-000013 створено без товарів.',
              'fix': {
                'kind': 'ACTION',
                'target': 'DOCUMENT',
                'object': 'vat.tax_invoice',
                'how': 'Заповніть «Товари» податкової накладної.',
              },
            },
            {
              'field': '',
              'code': 'vat.generated_goods_guessed',
              'message': 'Товари ПН-000014 взято з реалізації.',
              'cause': 'Оплату не прив\'язано до реалізації.',
            },
          ],
        }),
      ),
    );
    final warnings = _screen(tester).generateResultDialog.warnings;
    expect(warnings.codes, [
      'vat.generated_without_goods',
      'vat.generated_goods_guessed',
    ]);
    final [noGoods, guessed] = warnings.banners;
    expect(noGoods.message, 'ПН-000013 створено без товарів.');
    expect(noGoods.details, ['Заповніть «Товари» податкової накладної.']);
    expect(guessed.details, ['Оплату не прив\'язано до реалізації.']);
  });

  testWidgets('a forming without warnings shows none', (tester) async {
    await openDialog<Document>(
      tester,
      (c) => showGenerateResultDialog(
        c,
        periodLabel: 'березень 2026',
        result: GenerateResult.fromJson(const {
          'created': <Object?>[],
          'skipped': <Object?>[],
          'warnings': <Object?>[],
        }),
      ),
    );
    expect(_screen(tester).generateResultDialog.warnings.exists, isFalse);
  });

  testWidgets(
    'adjustments are named adjustments; the sums carry the sign of the server — a decrease «−», a change of the nomenclature as it comes',
    (tester) async {
      await openDialog<Document>(
        tester,
        (c) => showGenerateResultDialog(
          c,
          periodLabel: 'грудень 2026',
          result: GenerateResult.fromJson({
            'created': [
              for (final n in ['1', '2', '3'])
                {
                  'id': 'rk-$n',
                  'type': 'vat.tax_adjustment',
                  'number': 'РК-00000$n',
                  'date': '2026-12-31',
                  'status': 'POSTED',
                  'header': {'kind': 'DECREASE'},
                  'totals': {'total': '514.02', 'vat': '85.67'},
                  'signedTotal': '-514.02',
                  'signedVat': '-85.67',
                },
              {
                'id': 'rk-4',
                'type': 'vat.tax_adjustment',
                'number': 'РК-000004',
                'date': '2026-12-31',
                'status': 'POSTED',
                'header': {'kind': 'NOMENCLATURE'},
                'totals': {'total': '120.00', 'vat': '20.00'},
                'signedTotal': '120.00',
                'signedVat': '20.00',
              },
            ],
            'skipped': <Object?>[],
          }),
        ),
      );
      final dialog = _screen(tester).generateResultDialog;
      expect(dialog, showsText('Створено розрахунків коригування: 4'));
      expect(dialog.created('rk-1'), showsText('-514,02 грн • ПДВ -85,67'));
      // The client adds no sign itself: «Зміна номенклатури» gets no «−».
      expect(dialog.created('rk-4'), showsText('120,00 грн • ПДВ 20,00'));
    },
  );

  testWidgets('drafts are posted before sending only after a confirmation', (
    tester,
  ) async {
    final answer = await openDialog<bool>(
      tester,
      (c) => showPostBeforeSubmitDialog(
        c,
        drafts: [
          (number: 'ПН-12', adjustment: false),
          (number: 'ПН-13', adjustment: false),
        ],
      ),
    );
    final dialog = _screen(tester).postBeforeSubmitDialog;
    expect(dialog.title, 'Провести чернетки ПН?');
    expect(dialog, showsTextContaining('ПН-12, ПН-13 ще не проведено'));
    await dialog.confirm();
    expect(answer.value, isTrue);

    final single = await openDialog<bool>(
      tester,
      (c) => showPostBeforeSubmitDialog(
        c,
        drafts: [(number: 'ПН-12', adjustment: false)],
      ),
    );
    expect(
      _screen(tester).postBeforeSubmitDialog.title,
      'Провести чернетку ПН?',
    );
    await _screen(tester).postBeforeSubmitDialog.dismiss();
    expect(single.value, isFalse);
  });

  testWidgets('drafts in the locked period are named at once and only the '
      'rest is sent; adjustments are not called tax invoices', (tester) async {
    final answer = await openDialog<bool>(
      tester,
      (c) => showPostBeforeSubmitDialog(
        c,
        drafts: const [],
        locked: [
          (number: 'РК-000002', adjustment: true),
          (number: 'РК-000003', adjustment: true),
        ],
        lockDate: '2026-10-31',
        others: 2,
      ),
    );
    final dialog = _screen(tester).postBeforeSubmitDialog;
    expect(dialog.title, 'Надіслати решту?');
    expect(
      dialog,
      showsTextContaining(
        'Розрахунки коригування РК-000002, РК-000003 — у закритому періоді '
        '(дата заборони змін 31.10.2026): їх не буде проведено й надіслано',
      ),
    );
    expect(dialog, isNot(showsTextContaining('Податкові накладні')));
    expect(dialog, isNot(showsTextContaining('Провести і надіслати')));
    await dialog.confirm();
    expect(answer.value, isTrue);

    // A draft that can be posted and a locked one: both named, the button posts
    // and sends the rest.
    final mixed = await openDialog<bool>(
      tester,
      (c) => showPostBeforeSubmitDialog(
        c,
        drafts: [(number: 'РК-000004', adjustment: true)],
        locked: [(number: 'ПН-000009', adjustment: false)],
        lockDate: '2026-10-31',
      ),
    );
    final both = _screen(tester).postBeforeSubmitDialog;
    expect(both.title, 'Провести чернетку РК?');
    expect(
      both,
      showsTextContaining('Податкову накладну ПН-000009 — у закритому періоді'),
    );
    expect(
      both,
      showsTextContaining(
        'Розрахунок коригування РК-000004 ще не проведено. До ЄРПН надсилають '
        'лише проведені документи: його буде проведено',
      ),
    );
    expect(both, showsText('Провести і надіслати решту'));
    await both.dismiss();
    expect(mixed.value, isFalse);
  });

  testWidgets('when every unsent document is a draft of the locked period '
      'there is nothing to send', (tester) async {
    final answer = await openDialog<bool>(
      tester,
      (c) => showPostBeforeSubmitDialog(
        c,
        drafts: const [],
        locked: [(number: 'РК-000002', adjustment: true)],
        lockDate: '2026-10-31',
      ),
    );
    final dialog = _screen(tester).submitNothingDialog;
    expect(dialog, isShown);
    expect(
      dialog,
      showsTextContaining(
        'Розрахунок коригування РК-000002 — у закритому періоді (дата '
        'заборони змін 31.10.2026): його не буде проведено й надіслано',
      ),
    );
    expect(_screen(tester).postBeforeSubmitDialog, isNotShown);
    await dialog.dismiss();
    expect(answer.value, isFalse);
  });
}
