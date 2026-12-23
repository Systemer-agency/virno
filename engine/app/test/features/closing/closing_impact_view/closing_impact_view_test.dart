// Tests «Що зміниться після перезакриття» (`ClosingImpactView`), what
// `closing.impact.start` says about a month: the changed lines of the trial
// balance «до / після / різниця», the changed entries of the steps, the VAT
// declaration, the later months, why the month needs a re-closing (the norm it
// used and the version that changed); the case where nothing changes; a
// re-closing that would fail; and scrolling from the keyboard.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/api/job_runner.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/closing/closing_impact.dart';
import 'package:oblik/features/closing/closing_impact_view/closing_impact_view.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../closing_fixtures.dart';
import 'closing_impact_view_harness.dart';

final _october = Period(2026, 10);

/// The text of a cell with the no-break spaces of amounts replaced by spaces.
String _n(String text) => text.replaceAll('\u00a0', ' ');

Future<ClosingImpactViewHarness> _pump(
  WidgetTester tester,
  JsonMap json, {
  Size window = const Size(1600, 1000),
  Future<RepostCheck> Function(JobControl control)? onRepostCheck,
}) async {
  final report = ClosingImpact.fromJson(json);
  await pumpHost(
    tester,
    ClosingImpactView(
      impact: report.month(_october)!,
      later: report.laterChanged(_october),
      onRepostCheck: onRepostCheck,
    ),
    window: window,
  );
  return ScreenHarness(tester).first(ClosingImpactViewHarness.kind);
}

void main() {
  testWidgets('a backdated change: the trial balance before and after, the '
      'steps give the same result, the declaration does not change, the next '
      'month changes too', (tester) async {
    final view = await _pump(tester, impactJson());
    expect(view, showsText('Що зміниться після перезакриття: Жовтень 2026'));
    final tb = view.trialBalance;
    expect(tb.rowCount, 2);
    expect(_n(tb.cell(0, 'Рахунок')), '281');
    expect(_n(tb.cell(0, 'Назва')), 'Товари на складі');
    expect(_n(tb.cell(0, 'Сальдо до')), 'Дт 243 482,00');
    expect(_n(tb.cell(0, 'Сальдо після')), 'Дт 244 482,00');
    // The balance difference is shown as a balance, with its side, not a bare
    // sign.
    expect(_n(tb.cell(0, 'Різниця')), 'Дт +1 000,00');
    expect(_n(tb.cell(0, 'Оборот Дт, різниця')), '+1 000,00');
    expect(_n(tb.cell(0, 'Оборот Кт, різниця')), '—');
    expect(_n(tb.cell(1, 'Рахунок')), '632');
    expect(_n(tb.cell(1, 'Сальдо до')), 'Кт 40 000,00');
    expect(_n(tb.cell(1, 'Сальдо після')), 'Кт 41 000,00');
    expect(_n(tb.cell(1, 'Різниця')), 'Кт +1 000,00');
    expect(
      view.stepsUnchanged.text,
      'Кроки закриття дадуть той самий результат',
    );
    expect(view.vatUnchanged.text, 'Без змін');
    expect(
      view.later.text,
      contains(
        'Перезакриття зачепить і наступні закриті місяці: Листопад 2026',
      ),
    );
  });

  testWidgets('the changed entries of a step and the lines of the '
      'declaration', (tester) async {
    final view = await _pump(
      tester,
      impactJson(
        laterChanges: false,
        steps: [
          {
            'code': 'inventory.costing_check',
            'label': 'Собівартість реалізації',
            'changes': [
              {
                'dr': '902',
                'dr\$': 'Собівартість реалізованих товарів',
                'cr': '281',
                'cr\$': 'Товари на складі',
                'before': '49100.00',
                'after': '49600.00',
                'delta': '500.00',
              },
            ],
          },
        ],
        vat: [
          {
            'code': '10.1',
            'label': 'Операції з придбання з ПДВ',
            'baseBefore': '20000.00',
            'baseAfter': '21000.00',
            'vatBefore': '4000.00',
            'vatAfter': '4200.00',
          },
          {
            'code': '19.1',
            'label':
                'Перевищення від\'ємного значення над сумою за п. 200¹.3 '
                'ПКУ (графа 3 — сума за п. 200¹.3 на момент подання)',
            'baseBefore': '8000.00',
            'baseAfter': '9000.00',
            'vatBefore': '0.00',
            'vatAfter': '0.00',
          },
          {
            'code': 'payable',
            'label': 'ПДВ до сплати',
            'baseBefore': '0.00',
            'baseAfter': '0.00',
            'vatBefore': '1200.00',
            'vatAfter': '1000.00',
          },
        ],
      ),
    );
    final steps = view.steps;
    expect(_n(steps.cell(0, 'Крок закриття')), 'Собівартість реалізації');
    expect(_n(steps.cell(0, 'Дт')), '902');
    expect(_n(steps.cell(0, 'Кт')), '281');
    expect(_n(steps.cell(0, 'Було')), '49 100,00');
    expect(_n(steps.cell(0, 'Стане')), '49 600,00');
    expect(_n(steps.cell(0, 'Різниця')), '+500,00');
    final vat = view.vat;
    expect(_n(vat.cell(0, 'Рядок')), '10.1. Операції з придбання з ПДВ');
    expect(_n(vat.cell(0, 'ПДВ стане')), '4 200,00');
    // Line 19.1 keeps the amount of п. 200¹.3 ПКУ in the base columns and says
    // so (VAT line 19.1).
    expect(
      _n(vat.cell(1, 'Рядок')),
      '19.1. Перевищення від\'ємного значення над сумою за п. 200¹.3 ПКУ; у '
      'графах «База» — сама сума за п. 200¹.3 ПКУ на момент подання',
    );
    expect(_n(vat.cell(1, 'База стане')), '9 000,00');
    expect(_n(vat.cell(2, 'Рядок')), 'ПДВ до сплати');
    expect(_n(vat.cell(2, 'ПДВ було')), '1 200,00');
    expect(view, showsTextContaining('п. 50.1 ПКУ'));
    expect(view.later.exists, isFalse);
  });

  testWidgets('the reasons of the server: the norm the month used and the '
      'version that changed', (tester) async {
    final one = await _pump(
      tester,
      impactJson(
        reasons: [
          {
            'kind': 'NORM',
            'norm': 'min_wage',
            'from': '2026-10-01',
            'before': '8647.00',
            'after': '9000.00',
            'text':
                'Змінилась версія норми «Мінімальна заробітна плата (місячна)» з '
                '01.10.2026',
          },
        ],
      ),
    );
    expect(
      one.reasons.text,
      'Чому потрібне перезакриття: Змінилась версія норми «Мінімальна '
      'заробітна плата (місячна)» з 01.10.2026.',
    );
    final two = await _pump(
      tester,
      impactJson(
        reasons: [
          {
            'kind': 'NORM',
            'text': 'Додано версію норми «Ставка ЄСВ» з 01.10.2026',
          },
          {'kind': 'INPUTS', 'text': 'Змінилися дані місяця після закриття'},
        ],
      ),
    );
    expect(two.reasons.text, contains('• Додано версію норми «Ставка ЄСВ»'));
    expect(two.reasons.text, contains('• Змінилися дані місяця'));
  });

  testWidgets('a month without reasons shows none', (tester) async {
    final view = await _pump(tester, impactJson());
    expect(view.reasons.exists, isFalse);
  });

  testWidgets('nothing changes', (tester) async {
    final view = await _pump(
      tester,
      impactJson(unchanged: true, laterChanges: false),
    );
    expect(view.unchanged.text, contains('Перезакриття нічого не змінить'));
    expect(view.trialBalance.exists, isFalse);
  });

  testWidgets('a re-closing that would fail says why', (tester) async {
    final view = await _pump(tester, impactJson(failed: true));
    expect(view.failed.text, contains('крок «Перевірка собівартості»'));
    expect(view, showsText('Від\'ємний залишок олії на 31.10.2026'));
  });

  testWidgets('the view is a Tab stop and the arrows, PgDn and End scroll it', (
    tester,
  ) async {
    final view = await _pump(
      tester,
      impactJson(),
      window: const Size(900, 260),
    );
    expect(view.maxOffset, greaterThan(0));
    await view.focus();
    final keys = HarnessKeyboard(tester);
    await keys.press(LogicalKeyboardKey.arrowDown);
    expect(view.offset, greaterThan(0));
    await keys.press(LogicalKeyboardKey.end);
    expect(view.offset, view.maxOffset);
    await keys.press(LogicalKeyboardKey.home);
    expect(view.offset, 0);
    await keys.press(LogicalKeyboardKey.pageDown);
    expect(view.offset, greaterThan(0));
  });

  testWidgets('a narrow box scrolls the tables sideways instead of squeezing '
      'the names (the dialog of a re-closing)', (tester) async {
    final view = await _pump(
      tester,
      impactJson(),
      window: const Size(560, 700),
    );
    expect(view.tablesScrollSideways, isTrue);
    expect(view.trialBalanceWidth, 760);
    expect(
      _n(view.trialBalance.cell(1, 'Назва')),
      'Розрахунки з іноземними постачальниками',
    );
    final wide = await _pump(
      tester,
      impactJson(),
      window: const Size(1600, 900),
    );
    expect(wide.tablesScrollSideways, isFalse);
  });

  testWidgets('the documents that would give other entries '
      'after a repost — on demand, with what changes; a refused one; none', (
    tester,
  ) async {
    var calls = 0;
    final view = await _pump(
      tester,
      impactJson(),
      onRepostCheck: (_) async {
        calls++;
        return RepostCheck.fromJson({
          'ok': false,
          'reposted': 12,
          'recorders': 14,
          'differences': [
            {
              'document': 'd1',
              r'document$': 'Коригування надходження КН-000003 від 14.10.2026',
              'date': '2026-10-14',
              'sources': ['primary', 'vat.registers'],
            },
          ],
          'errors': [
            {
              'document': 'd2',
              'message': 'Видаткова накладна РН-000007: недостатньо товару',
            },
          ],
        });
      },
    );
    expect(calls, 0, reason: 'the trial repost runs only on demand');
    expect(view.repost.exists, isFalse);
    expect(view.repostRun.label, 'Перевірити документи');
    await view.repostRun.tap();
    expect(calls, 1);
    final t = view.repost;
    expect(t.rowCount, 1);
    expect(
      t.cell(0, 'Документ'),
      'Коригування надходження КН-000003 від 14.10.2026',
    );
    expect(t.cell(0, 'Дата'), '14.10.2026');
    expect(
      t.cell(0, 'Що зміниться'),
      'проводки й рухи документа, розрахунок «vat.registers»',
    );
    expect(view.repostRefused.text, contains('недостатньо товару'));
    expect(view.repostNone.exists, isFalse);
  });

  testWidgets('a repost that changes nothing says so with the count', (
    tester,
  ) async {
    final view = await _pump(
      tester,
      impactJson(),
      onRepostCheck: (_) async =>
          RepostCheck.fromJson({'ok': true, 'reposted': 5, 'recorders': 5}),
    );
    await view.repostRun.tap();
    expect(
      view.repostNone.text,
      'Перепроведення нічого не змінить: перевірено документів — 5.',
    );
    expect(view.repost.exists, isFalse);
  });

  testWidgets('without the callback there is no repost section', (
    tester,
  ) async {
    final view = await _pump(tester, impactJson());
    expect(view.repostRun.exists, isFalse);
  });
}
