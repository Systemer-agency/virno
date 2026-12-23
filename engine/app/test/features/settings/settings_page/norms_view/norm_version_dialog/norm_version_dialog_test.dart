// Checks «Нова версія» of a norm (`NormVersionDialog`): the value editor that
// matches the norm's form, the basis split into its parts, the notes that
// follow the typed date (a built-in version overridden, a version of the
// accountant replaced), the rows of a list, the trial write with the closed
// months and the server errors under the fields.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/formatters.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/features/settings/settings_api.dart';
import 'package:oblik/features/settings/settings_page/norms_view/norm_version_dialog/norm_version_dialog.dart';

import '../../../../../harness_core/harness.dart';
import '../../../../../support/dialog_host.dart';
import '../../../settings_fixtures.dart';
import '../norm_closed_months_dialog/norm_closed_months_dialog_harness.dart';
import 'norm_version_dialog_harness.dart';

NormInfo _norm(String code) => NormInfo.fromJson(
  normsList('2026-03-20').firstWhere((n) => n['code'] == code),
);

List<NormVersion> _history(String code) => [
  for (final v in normVersions[code] ?? const <JsonMap>[])
    NormVersion.fromJson(v),
];

/// The writes the dialog made and what each answered.
class _Writes {
  _Writes({this.months = const [], this.mayTouchClosed = true});

  final List<JsonMap> months;
  final bool mayTouchClosed;
  final calls = <({NormVersion v, bool trial, bool confirm})>[];

  Future<NormWriteResult> call(
    NormVersion v, {
    required bool trial,
    required bool confirm,
  }) async {
    calls.add((v: v, trial: trial, confirm: confirm));
    return NormWriteResult.fromJson(
      normWrite(
        {if (trial) 'trial': true},
        months: months,
        mayTouchClosed: mayTouchClosed,
        reason: 'Немає права «Версія норми в закритому періоді»',
      ),
    );
  }
}

Future<(DialogAnswer<NormVersion>, NormVersionDialogHarness)> _open(
  WidgetTester tester,
  String code,
  _Writes writes, {
  NormVersion? base,
}) async {
  final answer = await openDialog<NormVersion>(
    tester,
    (c) => showAppDialog<NormVersion>(
      c,
      builder: (_) => NormVersionDialog(
        norm: _norm(code),
        history: _history(code),
        base: base,
        write: writes.call,
      ),
    ),
  );
  return (answer, ScreenHarness(tester).first(NormVersionDialogHarness.kind));
}

void main() {
  group('NormVersionDialog', () {
    testWidgets('the fields of a version: dates, the value with its unit as '
        'the hint, the basis decomposed', (tester) async {
      final (_, dialog) = await _open(tester, 'min_wage', _Writes());
      expect(dialog.title, 'Нова версія: Мінімальна заробітна плата (місячна)');
      expect(dialog.fieldNames, [
        'validFrom',
        'validTo',
        'value',
        'status',
        'act',
        'actDate',
        'legalRef',
        'redaction',
        'note',
      ]);
      expect(dialog.value.meta.hint, 'грн');
      expect(dialog.status.value, 'Нормативний акт');
      expect(dialog.screen.focusedFieldName, 'validFrom');
      expect(
        dialog,
        showsText('Нова версія: Мінімальна заробітна плата (місячна)'),
      );
    });

    testWidgets('a version that touches no closed month: the trial, then the '
        'write at once', (tester) async {
      final writes = _Writes();
      final (answer, dialog) = await _open(tester, 'esv_max_base_mult', writes);
      await dialog.validFrom.commitText('01.01.2027');
      await dialog.value.commitText('20');
      await dialog.act.commitText('Закон про Держбюджет-2027');
      await dialog.legalRef.commitText('ст. 45');
      await dialog.keys.submit();
      expect(
        [for (final c in writes.calls) (c.trial, c.confirm)],
        [(true, false), (false, false)],
      );
      expect(writes.calls.last.v.toJson(), {
        'code': 'esv_max_base_mult',
        'validFrom': '2027-01-01',
        'value': '20',
        'status': 'ENACTED',
        'legalRef': 'ст. 45',
        'act': 'Закон про Держбюджет-2027',
      });
      expect(answer.value?.validFrom, '2027-01-01');
      expect(dialog, isNotShown);
    });

    testWidgets('a version in a closed month: the question with the months '
        'of the server; Esc keeps the dialog, the confirmation writes', (
      tester,
    ) async {
      final writes = _Writes(months: marchClosed);
      final (answer, dialog) = await _open(tester, 'min_wage', writes);
      await dialog.validFrom.commitText('01.03.2026');
      await dialog.value.commitText('9100');
      await dialog.save();
      final ask = ScreenHarness(tester)
          .first(NormClosedMonthsDialogHarness.kind);
      expect(ask.title, 'Записати версію в закритий період?');
      expect(
        ask.what,
        // As the card shows the amounts of the norm: with kopecks.
        '«Мінімальна заробітна плата (місячна)» з 01.03.2026: '
        '${Fmt.amount('9100')}',
      );
      expect(
        ask.warning.messages.single,
        contains('ТОВ «Ромашка» — березень 2026'),
      );
      expect(ask.cancelHasFocus, isTrue);
      await ask.keys.escape();
      expect(writes.calls, hasLength(1));
      expect(dialog, isShown);
      expect(dialog.saveButton.isEnabled, isTrue);

      await dialog.save();
      await ScreenHarness(tester)
          .first(NormClosedMonthsDialogHarness.kind)
          .ok();
      expect(
        [for (final c in writes.calls) (c.trial, c.confirm)],
        [(true, false), (true, false), (false, true)],
      );
      expect(answer.value?.value, '9100');
    });

    testWidgets('without the right to change closed months the write is '
        'disabled with the reason', (tester) async {
      final writes = _Writes(months: marchClosed, mayTouchClosed: false);
      final (_, dialog) = await _open(tester, 'min_wage', writes);
      await dialog.validFrom.commitText('01.03.2026');
      await dialog.value.commitText('9100');
      await dialog.save();
      final ask = ScreenHarness(tester)
          .first(NormClosedMonthsDialogHarness.kind);
      expect(ask.okButton.isEnabled, isFalse);
      expect(
        ask.refusal.message,
        'Немає права «Версія норми в закритому періоді»',
      );
      expect(ask, showsText('Немає права «Версія норми в закритому періоді»'));
    });

    testWidgets('the date of a built-in version: it is overridden and stays '
        'in the history; the date of an own one: it is replaced', (
      tester,
    ) async {
      final (_, dialog) = await _open(tester, 'min_wage', _Writes());
      await dialog.validFrom.commitText('01.01.2025');
      expect(
        dialog.overridesNotice.message,
        'На 01.01.2025 є вбудована версія (8 000,00): вона лишиться в '
        'історії, діятиме ваша. Повернути вбудовану — «Прийняти вбудовану» в '
        'історії норми.',
      );
      expect(dialog.has(NoticeBannerHarness.kind), isTrue);
      await dialog.validFrom.commitText('01.01.2026');
      expect(
        dialog.replacesNotice.message,
        'Ваша версія з 01.01.2026 (9 000,00) уже є — її буде замінено.',
      );
      expect(dialog, showsTextContaining('її буде замінено'));
    });

    testWidgets('F2 from a version starts from its value and basis', (
      tester,
    ) async {
      final base = _history('esv_max_base_mult')[1];
      final (_, dialog) = await _open(
        tester,
        'esv_max_base_mult',
        _Writes(),
        base: base,
      );
      expect(dialog.validFrom.text, '01.01.2025');
      expect(dialog.value.text, '20');
      expect(dialog.act.text, 'Закон № 4059-IX');
      expect(dialog.legalRef.text, 'ст. 39');
      expect(
        dialog,
        showsText(
          'Нова версія: Максимальна база ЄСВ, кількість '
          'мінімальних зарплат',
        ),
      );
    });

    testWidgets('a choice: the variants of the norm', (tester) async {
      final writes = _Writes();
      final (_, dialog) = await _open(
        tester,
        'vat.reg_deadline_regime',
        writes,
      );
      await dialog.validFrom.commitText('01.01.2027');
      await dialog.value.choose('звичайний');
      await dialog.keys.submit();
      expect(writes.calls.last.v.value, 'STANDARD');
      expect(writes.calls, hasLength(2));
    });

    testWidgets('a list: rows by its columns, a flag as yes / no, a number as '
        'a number', (tester) async {
      final writes = _Writes();
      final (_, dialog) = await _open(
        tester,
        'vat_rates',
        writes,
        base: _history('vat_rates')[1],
      );
      expect(dialog.fieldNames, isNot(contains('value')));
      expect(dialog.rows.rowCount, 3);
      expect(dialog.cell(2, 'code').text, '14');
      await dialog.addRow();
      await dialog.cell(3, 'code').commitText('0');
      await dialog.cell(3, 'percent').commitText('0');
      await dialog.validFrom.commitText('01.01.2027');
      await dialog.keys.submit();
      expect(
        writes.calls.last.v.value,
        '[{"code":"20","percent":20,"standard":true},'
        '{"code":"7","percent":7,"standard":false},'
        '{"code":"14","percent":14,"standard":false},'
        '{"code":"0","percent":0,"standard":false}]',
      );
      expect(dialog, isNotShown);
    });

    testWidgets('a list without rows is not written', (tester) async {
      final writes = _Writes();
      final (_, dialog) = await _open(tester, 'vat_rates', writes);
      await dialog.validFrom.commitText('01.01.2027');
      await dialog.save();
      expect(dialog.rowsError, 'Додайте рядки переліку');
      expect(writes.calls, isEmpty);
      expect(dialog, showsText('Додайте рядки переліку'));
    });

    testWidgets('empty date and value are not sent; the messages of the '
        'server stand under the fields', (tester) async {
      final writes = _Writes();
      final (_, dialog) = await _open(tester, 'min_wage', writes);
      await dialog.save();
      expect(dialog.validFrom.errorText, 'Не заповнено поле «Діє з»');
      expect(dialog.value.errorText, 'Не заповнено поле «Значення»');
      expect(writes.calls, isEmpty);
      expect(dialog, showsText('Не заповнено поле «Значення»'));
    });

    testWidgets('a refusal of the server keeps the dialog with the input', (
      tester,
    ) async {
      final answer = await openDialog<NormVersion>(
        tester,
        (c) => showAppDialog<NormVersion>(
          c,
          builder: (_) => NormVersionDialog(
            norm: _norm('min_wage'),
            history: _history('min_wage'),
            write: (v, {required trial, required confirm}) async =>
                throw const RpcException(
                  code: RpcErrorCode.validation,
                  message: 'Помилка перевірки даних',
                  data: {
                    'kind': 'VALIDATION',
                    'messages': [
                      {'field': 'value', 'message': 'значення має бути числом'},
                    ],
                  },
                ),
          ),
        ),
      );
      final dialog = ScreenHarness(tester).first(NormVersionDialogHarness.kind);
      await dialog.validFrom.commitText('01.07.2026');
      await dialog.value.commitText('9000');
      await dialog.save();
      expect(dialog.value.errorText, 'значення має бути числом');
      expect(dialog.validFrom.text, '01.07.2026');
      expect(answer.closed, isFalse);
      expect(dialog, showsText('значення має бути числом'));
    });
  });
}
