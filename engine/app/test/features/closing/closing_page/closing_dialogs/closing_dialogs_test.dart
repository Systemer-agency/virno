// Tests the closing dialogs on their own: months close in order (the earlier
// open ones first) with or without the lock date, reopening a month reopens the
// later closed ones, the year closes after its months, and the result of a run
// shows its sections, its error and, after a preview, «Закрити місяць».
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/org_profile.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/features/closing/closing_models.dart';
import 'package:oblik/features/closing/closing_plan.dart';
import 'package:oblik/features/closing/closing_page/closing_dialogs/closing_dialogs.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/dialog_host.dart';
import '../../closing_fixtures.dart';
import 'closing_dialogs_harness.dart';

final _march = Period(2026, 3);

ClosingPlanStep _step(ClosingPlanStepKind kind, Period p) =>
    ClosingPlanStep(kind: kind, period: p, label: '${kind.name} ${p.label}');

/// A plan of the server (`closing.plan.get`) closing [months].
ClosingPlan _plan(
  List<ClosingPlanStep> steps, {
  required String label,
  String text = '',
  String? blocked,
}) => ClosingPlan(
  period: _march,
  goal: ClosingPlanGoal.close,
  steps: steps,
  feasible: blocked == null && steps.isNotEmpty,
  blocked: blocked,
  label: label,
  text: text,
  code: 'CLOSE:2026-03',
);

ScreenHarness _screen(WidgetTester tester) => ScreenHarness(tester);

void main() {
  testWidgets('one month: «Закрити місяць» with the lock date by default', (
    tester,
  ) async {
    final answer = await openDialog<bool>(
      tester,
      (c) => showCloseMonthDialog(
        c,
        target: _march,
        plan: _plan([
          _step(ClosingPlanStepKind.close, _march),
        ], label: 'Закрити місяць'),
        reclose: false,
      ),
    );
    final dialog = _screen(tester).closeMonthDialog;
    expect(dialog.title, 'Закриття місяця: Березень 2026');
    expect(dialog.confirmButton, showsText('Закрити місяць'));
    expect(dialog.lock, showsTextContaining('31.03.2026'));
    expect(dialog, isNot(showsTextContaining('Спершу буде закрито')));
    await dialog.confirm();
    expect(answer.value, isTrue);
  });

  testWidgets('the plan of the server word for word: its text, its steps, '
      'the button named by it; the lock can be left off', (tester) async {
    const text =
        'Спершу буде відкрито лютий 2026: це скасує закриття лютого 2026. '
        'Січень 2026 потребує перезакриття: його буде закрито ще раз.';
    final answer = await openDialog<bool>(
      tester,
      (c) => showCloseMonthDialog(
        c,
        target: _march,
        plan: _plan(
          [
            _step(ClosingPlanStepKind.open, Period(2026, 2)),
            _step(ClosingPlanStepKind.reclose, Period(2026, 1)),
            _step(ClosingPlanStepKind.close, Period(2026, 2)),
            _step(ClosingPlanStepKind.close, _march),
          ],
          label: 'Відкрити лютий, перезакрити січень і закрити 2 місяці',
          text: text,
        ),
        reclose: false,
      ),
    );
    final dialog = _screen(tester).closeMonthDialog;
    expect(
      dialog.confirmButton,
      showsText('Відкрити лютий, перезакрити січень і закрити 2 місяці'),
    );
    expect(dialog, showsTextContaining(text));
    expect(dialog, showsTextContaining('2. reclose Січень 2026'));
    await dialog.toggleLock();
    await dialog.confirm();
    expect(answer.value, isFalse);
  });

  testWidgets('a plan that cannot run: the button is off, the reason said', (
    tester,
  ) async {
    await openDialog<bool>(
      tester,
      (c) => showCloseMonthDialog(
        c,
        target: _march,
        plan: _plan(
          const [],
          label: 'Закрити місяць',
          blocked: 'Березень 2026 ще не настав',
        ),
        reclose: false,
      ),
    );
    final dialog = _screen(tester).closeMonthDialog;
    expect(dialog.confirmButton.isEnabled, isFalse);
    expect(dialog, showsTextContaining('Березень 2026 ще не настав'));
  });

  testWidgets('the run of a plan: the step in progress; «Зупинити» asks to '
      'stop after the month in progress; the dialog closes with the run', (
    tester,
  ) async {
    final steps = [
      _step(ClosingPlanStepKind.close, Period(2026, 1)),
      _step(ClosingPlanStepKind.close, Period(2026, 2)),
      _step(ClosingPlanStepKind.close, _march),
    ];
    final progress = PlanRunProgress(_plan(steps, label: 'Закрити 3 місяці'));
    final run = Completer<void>();
    final answer = await openDialog<void>(
      tester,
      (c) => showPlanRunDialog(c, progress: progress, until: run.future),
    );
    final dialog = _screen(tester).planRunDialog;
    expect(dialog.title, 'Закрити 3 місяці');
    expect(dialog.step, showsText('Крок 1 з 3: close Січень 2026'));
    progress.stepped(
      PlanStepReport(step: steps[0], done: 1, total: 3, next: steps[1]),
    );
    await dialog.settle();
    expect(dialog.step, showsText('Крок 2 з 3: close Лютий 2026'));
    await dialog.stop();
    expect(progress.stop, isTrue);
    expect(dialog.stopButton, showsText('Зупиняється…'));
    // Esc also acts as «Зупинити»: the dialog stays while the run is going.
    await dialog.keys.escape();
    expect(answer.closed, isFalse);
    run.complete();
    await _screen(tester).settle();
    expect(answer.closed, isTrue);
  });

  testWidgets('a month not ended yet: the dialog warns', (tester) async {
    final answer = await openDialog<bool>(
      tester,
      (c) => showCloseMonthDialog(
        c,
        target: _march,
        plan: _plan([
          _step(ClosingPlanStepKind.close, _march),
        ], label: 'Закрити місяць'),
        reclose: false,
        // The server's `closeNotice` of the month.
        notEnded:
            'Березень 2026 ще не закінчився (сьогодні 13.03.2026). Закриття '
            'запише амортизацію, курсові різниці на 31.03.2026 і фінансовий '
            'результат уже зараз',
      ),
    );
    final dialog = _screen(tester).closeMonthDialog;
    expect(
      dialog,
      showsTextContaining(
        'Березень 2026 ще не закінчився (сьогодні 13.03.2026). Закриття '
        'запише амортизацію, курсові різниці на 31.03.2026',
      ),
    );
    await dialog.confirm();
    expect(answer.value, isTrue);
  });

  testWidgets('a month closed again: «Перезакрити місяць»; Esc cancels', (
    tester,
  ) async {
    final answer = await openDialog<bool>(
      tester,
      (c) => showCloseMonthDialog(
        c,
        target: _march,
        plan: _plan([
          _step(ClosingPlanStepKind.reclose, _march),
        ], label: 'Перезакрити місяць'),
        reclose: true,
      ),
    );
    final dialog = _screen(tester).closeMonthDialog;
    expect(dialog.title, 'Перезакриття місяця: Березень 2026');
    expect(dialog.confirmButton, showsText('Перезакрити місяць'));
    await dialog.keys.escape();
    expect(answer.closed, isTrue);
    expect(answer.value, isNull);
  });

  testWidgets('reopening a month reopens the later closed ones too', (
    tester,
  ) async {
    final answer = await openDialog<bool>(
      tester,
      (c) => showReopenDialog(
        c,
        target: _march,
        months: [_march, Period(2026, 4)],
      ),
    );
    final dialog = _screen(tester).reopenDialog;
    expect(dialog.title, 'Відкрити місяць: Березень 2026');
    expect(
      dialog,
      showsTextContaining('буде відкрито пізніші закриті місяці: Квітень 2026'),
    );
    expect(dialog.primaryButton, showsText('Відкрити 2 місяці'));
    await dialog.confirm();
    expect(answer.value, isTrue);
  });

  testWidgets(
    'reopening a month names the steps the next closing does again, as the server names them',
    (tester) async {
      await openDialog<bool>(
        tester,
        (c) => showReopenDialog(
          c,
          target: _march,
          months: [_march],
          redone: const [
            'Нарахування єдиного податку',
            'Військовий збір ФОП',
            'ЄСВ за себе',
          ],
        ),
      );
      final dialog = _screen(tester).reopenDialog;
      expect(
        dialog,
        showsTextContaining(
          'Під час наступного закриття буде виконано повторно: Нарахування '
          'єдиного податку, Військовий збір ФОП, ЄСВ за себе.',
        ),
      );
      expect(dialog, hidesTextContaining('податок на прибуток'));
      await dialog.dismiss();

      // No step wrote entries, so nothing to redo is named.
      await openDialog<bool>(
        tester,
        (c) => showReopenDialog(c, target: _march, months: [_march]),
      );
      expect(
        _screen(tester).reopenDialog,
        hidesTextContaining('буде виконано повторно'),
      );
    },
  );

  testWidgets('the year says what the server does: the months not closed '
      'first, then the year', (tester) async {
    final answer = await openDialog<bool>(
      tester,
      (c) => showCloseYearDialog(
        c,
        year: 2026,
        unclosed: [Period(2026, 11), Period(2026, 12)],
      ),
    );
    final dialog = _screen(tester).closeYearDialog;
    expect(dialog.title, 'Закриття 2026 року');
    expect(
      dialog,
      showsText(
        'Не закрито: Листопад, Грудень 2026. Спершу буде закрито ці місяці '
        '— по черзі, потім — рік; дата заборони змін стане 31.12.2026. Якщо '
        'закрити місяць не вдасться, рік не буде закрито: причину покаже '
        'результат.',
      ),
    );
    // No promise of a refusal the server does not give.
    expect(dialog, hidesTextContaining('повідомить про причину відмови'));
    expect(dialog.confirmButton.text, 'Закрити 2 місяці і рік');
    await dialog.dismiss();
    expect(answer.value, isFalse);
  });

  testWidgets('an open December: «Закрити грудень і рік»', (tester) async {
    await openDialog<bool>(
      tester,
      (c) => showCloseYearDialog(c, year: 2026, unclosed: [Period(2026, 12)]),
    );
    final dialog = _screen(tester).closeYearDialog;
    expect(
      dialog,
      showsTextContaining(
        'Не закрито: Грудень 2026. Спершу буде закрито цей місяць, потім — '
        'рік; дата заборони змін стане 31.12.2026.',
      ),
    );
    expect(dialog.confirmButton.text, 'Закрити грудень і рік');
  });

  testWidgets('every month closed: «Закрити рік», no notice', (tester) async {
    await openDialog<bool>(
      tester,
      (c) => showCloseYearDialog(c, year: 2026, unclosed: const []),
    );
    final dialog = _screen(tester).closeYearDialog;
    expect(dialog.confirmButton.text, 'Закрити рік');
    expect(dialog, hidesTextContaining('Не закрито'));
  });

  testWidgets('the months to re-close are not promised a re-closing', (
    tester,
  ) async {
    await openDialog<bool>(
      tester,
      (c) => showCloseYearDialog(
        c,
        year: 2026,
        unclosed: const [],
        stale: [Period(2026, 3)],
      ),
    );
    final dialog = _screen(tester).closeYearDialog;
    expect(
      dialog,
      showsTextContaining(
        'Потребують перезакриття: Березень 2026. Закриття року їх не '
        'перезакриває',
      ),
    );
    expect(dialog.confirmButton.text, 'Закрити рік');
  });

  testWidgets('the year steps follow the profile: the profit tax only for '
      'its payer', (tester) async {
    await openDialog<bool>(
      tester,
      (c) => showCloseYearDialog(
        c,
        year: 2026,
        unclosed: const [],
        profile: const OrgProfile(
          kind: OrgKind.legal,
          taxSystem: OrgTaxSystem.general,
        ),
      ),
    );
    expect(
      _screen(tester).closeYearDialog,
      showsTextContaining('Буде визначено річний податок на прибуток'),
    );
    await _screen(tester).closeYearDialog.dismiss();

    await openDialog<bool>(
      tester,
      (c) => showCloseYearDialog(
        c,
        year: 2026,
        unclosed: const [],
        profile: const OrgProfile(
          kind: OrgKind.fop,
          taxSystem: OrgTaxSystem.single3,
        ),
      ),
    );
    final fop = _screen(tester).closeYearDialog;
    expect(fop, hidesTextContaining('податок на прибуток'));
    expect(fop, showsTextContaining('Рахунок 79 буде закрито на 441'));
  });

  testWidgets('the result of a preview: its error and «Закрити місяць»', (
    tester,
  ) async {
    final meta = {
      for (final m in closingStepsMeta)
        m['code'].toString(): ClosingStepDef.fromJson(asJsonMap(m)),
    };
    final answer = await openDialog<bool>(
      tester,
      (c) => showClosingResultDialog(
        c,
        title: 'Попередній розрахунок: Березень 2026',
        sections: [
          RunSection(
            title: 'Березень 2026',
            period: _march,
            result: ClosingRunResult.fromJson(runResult()),
          ),
        ],
        meta: meta,
        error: 'Сервер не відповів',
        note: 'Розрахунок без запису',
        proceedLabel: 'Закрити місяць',
      ),
    );
    final dialog = _screen(tester).closingResultDialog;
    expect(dialog.title, 'Попередній розрахунок: Березень 2026');
    expect(dialog, showsText('Розрахунок без запису'));
    expect(dialog, showsTextContaining('Сервер не відповів'));
    expect(dialog.proceedButton, showsText('Закрити місяць'));
    await dialog.proceed();
    expect(answer.value, isTrue);

    final closed = await openDialog<bool>(
      tester,
      (c) => showClosingResultDialog(
        c,
        title: 'Закриття: Березень 2026',
        sections: [
          RunSection(
            title: 'Березень 2026',
            result: ClosingRunResult.fromJson(runResult()),
          ),
        ],
        meta: meta,
      ),
    );
    final result = _screen(tester).closingResultDialog;
    expect(result.proceedButton, isNotShown);
    await result.closeResult();
    expect(closed.value, isFalse);
  });

  testWidgets('a preview shows the entries of every step and '
      'counts entries apart from the register movements', (tester) async {
    final result = ClosingRunResult.fromJson({
      'preview': true,
      'closed': false,
      'steps': [
        {
          'code': 'fx_revaluation',
          'status': 'DONE',
          // 3 entries + 2 register movements (settlements, money)
          'movements': 5,
          'entries': [
            {
              'dr': '84',
              r'dr$': 'Інші операційні витрати',
              'cr': '632',
              r'cr$': 'Розрахунки з іноземними постачальниками',
              'amount': '800.00',
              'content': 'Курсова різниця: 2 000,00 USD за курсом 42,5000',
            },
            {
              'dr': '945',
              'cr': '84',
              'amount': '800.00',
              'content': 'Списання витрат за елементами (рахунок 84)',
            },
            {
              'dr': '312',
              'cr': '714',
              'amount': '400.00',
              'content': 'Курсова різниця: 2 000,00 USD за курсом 42,5000',
            },
          ],
          'diagnostics': [
            {
              'severity': 'INFO',
              'code': 'fx_revalued',
              'message':
                  'Переоцінено валютних залишків: 2; курсові доходи '
                  '400,00 грн, курсові втрати 800,00 грн',
            },
          ],
        },
        {
          'code': 'assets.depreciation',
          'status': 'SKIPPED',
          'movements': 0,
          'skipReason':
              'У місяці немає даних для цього кроку: проводок і рухів '
              'не потрібно',
        },
      ],
    });
    await openDialog<bool>(
      tester,
      (c) => showClosingResultDialog(
        c,
        title: 'Попередній перегляд закриття: Серпень 2026',
        sections: [RunSection(title: 'Серпень 2026', result: result)],
        meta: const {},
        proceedLabel: 'Закрити місяць',
      ),
    );
    final dialog = _screen(tester).closingResultDialog;
    expect(
      dialog,
      showsText(
        'Кроків: 2 · виконано 1 · пропущено 1 · проводок 3 · '
        'рухів регістрів 2',
      ),
    );
    expect(dialog.steps.columns, contains('Проводок'));
    expect(dialog.steps.columns, contains('Рухів регістрів'));
    expect(dialog.steps.cell(0, 'Проводок'), showsText('3'));
    expect(dialog.steps.cell(0, 'Рухів регістрів'), showsText('2'));
    // A skipped step says why instead of «—».
    expect(
      dialog.steps.cell(1, 'Діагностика'),
      showsTextContaining('У місяці немає даних для цього кроку'),
    );
    final entries = dialog.entries('fx_revaluation');
    expect(entries.columns, ['Дт', 'Кт', 'Сума', 'Зміст']);
    expect(entries.rowCount, 3);
    expect(entries.cell(0, 'Дт'), showsText('84 Інші операційні витрати'));
    expect(entries.cell(0, 'Сума'), showsText('800,00'));
    expect(entries.cell(2, 'Дт'), showsText('312'));
    expect(entries.cell(2, 'Кт'), showsText('714'));
    expect(dialog, showsTextContaining('Переоцінено валютних залишків: 2'));
    expect(dialog.entries('assets.depreciation'), isNotShown);
  });

  testWidgets('a violated rule names what it found and opens '
      'its document', (tester) async {
    const error = RpcException(
      code: RpcErrorCode.integrity,
      message:
          'Операцію скасовано: порушено правило цілісності «Аванси '
          '(немонетарні статті) не переоцінюються на кінець місяця»',
      data: {
        'kind': 'INTEGRITY',
        'violations': [
          {
            'code': 'engine.advances_not_revalued',
            'label': 'Аванси (немонетарні статті) не переоцінюються',
            'norm': 'НП(С)БО 21 п. 6, 7 б)',
            'message':
                'Переоцінка 31.08.2026 переоцінила рахунок 371 (Anatolia '
                'Coffee Trading Ltd; Контракт TR-2026/08)',
            'document': closingDocId,
            r'document$': 'Закриття місяця ЗМ-000002 від 31.08.2026',
            'details': <String, Object?>{},
          },
        ],
      },
    );
    await openDialog<bool>(
      tester,
      (c) => showClosingResultDialog(
        c,
        title: 'Закриття не завершено',
        sections: const [],
        meta: const {},
        error: error,
      ),
    );
    final dialog = _screen(tester).closingResultDialog;
    final violations = dialog.violations;
    expect(
      violations,
      showsTextContaining(
        'рахунок 371 (Anatolia Coffee Trading Ltd; '
        'Контракт TR-2026/08)',
      ),
    );
    expect(violations, showsTextContaining('НП(С)БО 21 п. 6, 7 б)'));
    expect(violations, showsText('Відкрити документ'));
  });

  testWidgets('«Відкрити місяць» reminds of the reports '
      'already exported', (tester) async {
    await openDialog<bool>(
      tester,
      (c) => showReopenDialog(
        c,
        target: Period(2026, 1),
        months: [Period(2026, 1)],
        filed: const [
          FiledReport(
            'Декларація з ПДВ за Січень 2026 (J0200126.xml)',
            deadline: '2026-02-20',
          ),
        ],
        today: '2026-11-12',
      ),
    );
    final notice = _screen(tester).reopenFiledNotice;
    expect(notice, showsTextContaining('Декларація з ПДВ за Січень 2026'));
    expect(notice, showsTextContaining('«Уточнюючий» (п. 50.1 ПКУ)'));
    expect(notice, hidesTextContaining('Звітний новий'));

    await _screen(tester).reopenDialog.dismiss();
    await openDialog<bool>(
      tester,
      (c) => showReopenDialog(c, target: _march, months: [_march]),
    );
    expect(_screen(tester).reopenFiledNotice, isNotShown);
  });

  testWidgets('the reminder tells the deadlines apart and '
      'leaves the forms of documents out of «звітний новий / уточнюючий»', (
    tester,
  ) async {
    await openDialog<bool>(
      tester,
      (c) => showReopenDialog(
        c,
        target: Period(2026, 8),
        months: [Period(2026, 8)],
        filed: const [
          FiledReport(
            'Декларація з ПДВ за Серпень 2026 (J0200126.xml)',
            deadline: '2026-09-21',
          ),
          FiledReport(
            'Розрахунок ЄСВ за Жовтень 2026 (J0500111.xml)',
            deadline: '2026-11-19',
          ),
          FiledReport('Розрахунок коригування за Серпень 2026 (J1201216.xml)'),
        ],
        today: '2026-11-12',
      ),
    );
    final notice = _screen(tester).reopenFiledNotice;
    expect(
      notice,
      showsTextContaining(
        'Граничний строк подання минув: Декларація з ПДВ за Серпень 2026 '
        '(J0200126.xml). Якщо зміни торкнуться показників, подайте '
        '«Уточнюючий» (п. 50.1 ПКУ).',
      ),
    );
    expect(
      notice,
      showsTextContaining(
        'Строк подання ще триває: Розрахунок ЄСВ за Жовтень 2026 '
        '(J0500111.xml) — до 19.11.2026.',
      ),
    );
    expect(
      notice,
      showsTextContaining(
        'Вивантажено документи: Розрахунок коригування за Серпень 2026 '
        '(J1201216.xml). Це не звітність за період',
      ),
    );
  });
}
