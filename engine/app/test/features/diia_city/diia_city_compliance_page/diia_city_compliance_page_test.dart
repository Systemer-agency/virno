// Tests «Дія Сіті: відповідність вимогам»: the months of the year from the
// register, the state of each month, the surcharges per person, the manual
// record (Enter) and its removal (Del). The numbers come from the scenario
// `payroll/diia-city-noncompliant-month-surcharge` (листопад 2026: 4 ×
// 30 000,00, exchange rate 48,00 → 625,00 € < 1 200 €, 4 < 9; Дт 949 Кт 641
// 15 600,00, ЄСВ 18 790,64).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/diia_city/diia_city_api.dart';
import 'package:oblik/features/diia_city/diia_city_compliance_page/diia_city_compliance_page.dart';

import '../../../harness_core/harness.dart';
import '../../../support/app_fonts.dart';
import '../../../support/test_app.dart';
import '../diia_city_compliance_dialog/diia_city_compliance_dialog_harness.dart';
import '../diia_city_tax_debt_dialog/diia_city_tax_debt_dialog_harness.dart';
import '../diia_city_fixtures.dart';
import 'diia_city_compliance_page_harness.dart';

const _employee = '0192f000-0000-7000-8000-0000000e0001';

final _november = <String, Object?>{
  'payTotal': '120000.00',
  'specialists': 4,
  'eurRate': '48.0000',
  'avgPayEur': '625.00',
  'accruedTotal': '120000.00',
  'avgAccruedEur': '625.00',
  'avgPaidOk': false,
  'avgAccruedOk': false,
  'avgPayOk': false,
  'headcountOk': false,
  'transition': false,
  'compliant': false,
  'surcharge': '15600.00',
  'esvSurcharge': '18790.64',
  'persons': [
    {
      'employee': _employee,
      r'employee$': 'Коваленко Ірина Петрівна',
      'base': '30000.00',
      'surcharge': '3900.00',
      'esvSurcharge': '4697.66',
    },
  ],
};

// Scenario `payroll/diia-city-tax-debt-month-esv-only`: листопад 2026, 9 ×
// 100 000,00. The requirements of п. 2, 3 ч. 1 are met and a tax debt is
// marked, so ЄСВ is 900 000 × 22 % − 9 × 1 902,34 = 180 878,94, with no
// additional ПДФО.
final _novemberTaxDebt = <String, Object?>{
  'payTotal': '900000.00',
  'specialists': 9,
  'eurRate': '48.0000',
  'avgPayEur': '2083.33',
  'accruedTotal': '900000.00',
  'avgAccruedEur': '2083.33',
  'avgPaidOk': true,
  'avgAccruedOk': true,
  'avgPayOk': true,
  'headcountOk': true,
  'transition': false,
  'compliant': true,
  'taxDebtOk': false,
  'esvMinimum': false,
  'surcharge': '0.00',
  'esvSurcharge': '180878.94',
  'persons': <Object?>[],
  'taxDebtMark': {'taxDebt': true, 'comment': 'Інтегрована картка платника'},
};

final _october = <String, Object?>{
  'payTotal': '100000.00',
  'specialists': 1,
  'eurRate': '45.0000',
  'avgPayEur': '2222.22',
  'accruedTotal': '120000.00',
  'avgAccruedEur': '2666.67',
  'avgPaidOk': true,
  'avgAccruedOk': true,
  'avgPayOk': true,
  'headcountOk': false,
  'transition': true,
  'compliant': true,
  'surcharge': '0.00',
  'esvSurcharge': '0.00',
  'persons': <Object?>[],
};

// The preliminary assessment of December 2026, which is not closed yet, with
// the numbers of the scenario
// `payroll/diia-city-preview-bonus-meets-requirement` (9 × 57 000,00 at 48,20 →
// 1 182,57 € < 1 200 €; ПДФО 66 690,00, ЄСВ 95 738,94).
final _decemberPreview = <String, Object?>{
  'preliminary': true,
  'checked': false,
  'payTotal': '0.00',
  'specialists': '9',
  'specialistsWhole': 9,
  'eurRate': '48.2',
  'accruedTotal': '513000.00',
  'accruedSpecialists': 9,
  'avgAccruedEur': '1182.57',
  'avgAccruedOk': false,
  'avgPayOk': false,
  'headcountOk': true,
  'transition': false,
  'compliant': false,
  'surcharge': '66690.00',
  'esvSurcharge': '95738.94',
  'persons': <Object?>[],
  'diagnostics': [
    {
      'severity': 'WARNING',
      'code': 'payroll.diia_avg_pay_below',
      'message':
          'Середньомісячна винагорода спеціалістів за грудень 2026 за '
          'нарахуваннями — 1 182,57 € (57 000,00 грн) — менша за 1 200 €',
    },
  ],
  'missing': [
    'Гіг-контракти діють, а акта за грудень 2026 ще немає: Гіг-контракт '
        '№ 7 (Лук\'яненко Леонід Петрович)',
  ],
};

Future<TestApp> _pump(
  WidgetTester tester,
  Map<String, Object?> months, {
  Map<String, Object?> previews = const {},
  String workingPeriod = '2026-11',
  String? today,
  List<String>? previewed,
  void Function(JsonMap params)? onSet,
  String? accountingStart,
  String? refusal,
  Size window = const Size(1600, 1000),
}) {
  // The answer of the server: the record of the month with `checked` and the
  // start of accounting of the organization.
  final rpc = diiaRpc()
    ..on('payroll.diiaCityCompliance.get', (p) {
      final record = months[p['period']];
      return {
        if (record is Map) ...record,
        'checked': record != null,
        'accountingStart': ?accountingStart,
      };
    })
    ..on(diiaCityCompliancePreviewMethod, (p) {
      previewed?.add(p['period'] as String);
      final record = previews[p['period']];
      return {
        'diagnostics': <Object?>[],
        'missing': <Object?>[],
        if (record is Map) ...record,
        'preliminary': true,
        'checked': false,
        'accountingStart': ?accountingStart,
      };
    })
    ..on('payroll.diiaCityCompliance.set', (p) {
      onSet?.call(p);
      if (p['clear'] == true) months.remove(p['period']);
      return null;
    })
    ..on(diiaCityTaxDebtSetMethod, (p) {
      onSet?.call(p);
      return null;
    });
  // The business date of the server (`system.info.get → today`).
  if (today != null) {
    final info = rpc.handlerOf('system.info.get')!;
    rpc.on('system.info.get', (p) async {
      final value = await info(p);
      return {...asJsonMap(value), 'today': today};
    });
  }
  // Without the right to write: the verdict of `api.method` for the caller.
  if (refusal != null) {
    rpc.on(
      'api.method',
      (p) => p['name'] == diiaCityComplianceSetMethod
          ? {'available': false, 'reason': refusal}
          : {'available': true},
    );
  }
  return pumpApp(
    tester,
    rpc,
    location: '/diia-city/compliance',
    store: {'session.period': workingPeriod},
    window: window,
  );
}

/// Why a role without the right cannot write the manual record.
const _noRight =
    'Немає права «Розрахунок зарплати». Ваші ролі: Керівник. '
    'Зверніться до адміністратора бази.';

void main() {
  // The widths of the columns follow their values, measured in the fonts of the
  // program.
  setUpAll(loadAppFonts);
  testWidgets('without the right to write the manual record Ins and Del '
      'say the reason of the server and write nothing', (tester) async {
    final calls = <JsonMap>[];
    final app = await _pump(
      tester,
      {'2026-11': _november},
      onSet: calls.add,
      refusal: _noRight,
    );
    final page = app.harness(DiiaCityCompliancePageHarness.kind);
    await page.months.select(10);
    await page.months.insert();
    expect(app.screen.has(DiiaCityComplianceDialogHarness.kind), isFalse);
    expect(app.screen, showsText(_noRight));
    await page.keys.deleteRow();
    expect(app.screen.has(DiiaCityComplianceDialogHarness.kind), isFalse);
    expect(calls, isEmpty);
  });

  testWidgets('the months of the year with the state and the surcharges', (
    tester,
  ) async {
    final app = await _pump(tester, {
      '2026-10': _october,
      '2026-11': _november,
    });
    final page = app.harness(DiiaCityCompliancePageHarness.kind);
    expect(page.page.title, 'Дія Сіті: відповідність вимогам');
    expect(page.months.rowCount, 12);
    expect(page.months.cell(0, 'Стан').text, 'не перевірено');
    expect(page.months.cell(9, 'Стан').text, 'виконано');
    expect(page.months.cell(9, 'Перехідний').text, 'так');
    expect(page.months.cell(10, 'Стан').text, 'не виконано');
    expect(page.months.cell(10, 'За виплатами (довідково), €').text, '625,00');
    expect(
      page.months.cell(9, 'За нарахуваннями, €').text,
      matches(RegExp(r'^2.666,67$')),
    );
    expect(page.months.cell(10, 'Спеціалістів').text, '4');
    expect(page.months.cell(10, 'Винагорода').text, 'ні');
    expect(
      page.months.cell(10, 'Донар. ПДФО').text,
      matches(RegExp(r'^15.600,00$')),
    );
    expect(
      page.months.cell(10, 'Донар. ЄСВ').text,
      matches(RegExp(r'^18.790,64$')),
    );

    await page.months.select(10);
    expect(
      page.details,
      showsTextContaining('Курс євро НБУ на 01.11.2026: 48'),
    );
    expect(
      page.details,
      showsTextContaining('Коваленко Ірина Петрівна: база 30'),
    );
  });

  testWidgets(
    'months before the start of accounting: «до початку обліку», as in the closing',
    (tester) async {
      final app = await _pump(tester, {
        '2026-11': _november,
      }, accountingStart: '2026-11-01');
      final page = app.harness(DiiaCityCompliancePageHarness.kind);
      expect(page.months.cell(0, 'Стан').text, 'до початку обліку');
      expect(page.months.cell(9, 'Стан').text, 'до початку обліку');
      expect(page.months.cell(10, 'Стан').text, 'не виконано');
      expect(page.months.cell(11, 'Стан').text, 'не перевірено');
      await page.months.select(9);
      expect(
        page.details,
        showsTextContaining('Жовтень 2026 — до початку обліку (01.11.2026)'),
      );
    },
  );

  testWidgets('Enter sets the marks by hand, Del removes the manual record', (
    tester,
  ) async {
    final calls = <JsonMap>[];
    final months = <String, Object?>{'2026-11': _november};
    final app = await _pump(tester, months, onSet: calls.add);
    final page = app.harness(DiiaCityCompliancePageHarness.kind);
    await page.months.select(10);
    await page.months.openSelected();
    final dialog = app.harness(DiiaCityComplianceDialogHarness.kind);
    expect(dialog.title, 'Відповідність вимогам вручну: Листопад 2026');
    await dialog.field('comment').enterText('Лист Мінцифри');
    months['2026-11'] = {
      'avgPayOk': true,
      'headcountOk': true,
      'manual': true,
      'comment': 'Лист Мінцифри',
    };
    await dialog.keys.submit();
    expect(calls.single['comment'], 'Лист Мінцифри');
    expect(page.months.cell(10, 'Стан').text, 'вручну: виконано');
    expect(page.details, showsTextContaining('Підстава: Лист Мінцифри'));

    await page.keys.deleteRow();
    final confirm = app.screen.confirmDialog;
    expect(confirm.title, 'Зняти ручний запис за Листопад 2026?');
    await confirm.confirm();
    expect(calls.last, {
      'org': calls.last['org'],
      'period': '2026-11',
      'clear': true,
    });
    expect(page.months.cell(10, 'Стан').text, 'не перевірено');
  });

  // A phone or a tablet has no Enter, F2, Ins or Del, so the manual record and
  // its removal are buttons of the month.
  testWidgets('a finger sets the marks by hand and removes the manual '
      'record by the buttons of the month', (tester) async {
    final calls = <JsonMap>[];
    final months = <String, Object?>{'2026-11': _november};
    final app = await _pump(tester, months, onSet: calls.add);
    final page = app.harness(DiiaCityCompliancePageHarness.kind);
    await page.months.select(10);
    await page.monthActions.action('manual').touch();
    final dialog = app.harness(DiiaCityComplianceDialogHarness.kind);
    expect(dialog.title, 'Відповідність вимогам вручну: Листопад 2026');
    await dialog.field('comment').enterText('Лист Мінцифри');
    months['2026-11'] = {
      'avgPayOk': true,
      'headcountOk': true,
      'manual': true,
      'comment': 'Лист Мінцифри',
    };
    await dialog.keys.submit();
    expect(calls.single['comment'], 'Лист Мінцифри');

    // As for a real user, the snack bar «Ручний запис … збережено» covers the
    // buttons for a while.
    await page.pump(const Duration(seconds: 10));
    await page.settle();
    await page.monthActions.action('clearManual').touch();
    await app.screen.confirmDialog.confirm();
    expect(calls.last['clear'], isTrue);
    expect(page.months.cell(10, 'Стан').text, 'не перевірено');
  });

  testWidgets('a month with the tax debt: its own state, the ground in the '
      'details, the button of the month opens the mark', (tester) async {
    final calls = <JsonMap>[];
    final app = await _pump(tester, {
      '2026-11': _novemberTaxDebt,
    }, onSet: calls.add);
    final page = app.harness(DiiaCityCompliancePageHarness.kind);
    await page.months.select(10);
    expect(page.months.cell(10, 'Стан').text, 'податковий борг');
    expect(page.months.cell(10, 'Донар. ЄСВ').text, '180\u00a0878,94');
    expect(page.details.text, contains('ставка ПДФО 5 % лишається'));
    expect(page.details.text, contains('Інтегрована картка платника'));
    await page.monthActions.action('taxDebt').touch();
    final dialog = app.harness(DiiaCityTaxDebtDialogHarness.kind);
    expect(dialog.title, 'Податковий борг: Листопад 2026');
    expect(dialog.field('taxDebt').isChecked, isTrue);
    await dialog.field('taxDebt').toggle();
    await dialog.keys.submit();
    expect(calls.single['period'], '2026-11');
    expect(calls.single['clear'], isTrue);
  });

  // A month computed by the closing step has nothing to remove, so «Зняти
  // ручний запис» must be off.
  testWidgets('a month without a manual record: «Зняти ручний запис» is off '
      'and Del says why, writing nothing', (tester) async {
    final calls = <JsonMap>[];
    final app = await _pump(tester, {'2026-11': _november}, onSet: calls.add);
    final page = app.harness(DiiaCityCompliancePageHarness.kind);
    await page.months.select(10);
    expect(page.monthActions.action('clearManual').isEnabled, isFalse);
    expect(page.monthActions.action('manual').isEnabled, isTrue);
    await page.keys.deleteRow();
    expect(
      app.screen,
      showsText(
        'За Листопад 2026 ручного запису немає: дані рахує крок закриття',
      ),
    );
    expect(calls, isEmpty);
  });

  // Held landscape the details under the table left the months no rows.
  testWidgets('on a phone held landscape the months keep their rows and the '
      'details follow them', (tester) async {
    final app = await _pump(tester, {
      '2026-11': _november,
    }, window: WindowSize.phoneLandscape);
    final page = app.harness(DiiaCityCompliancePageHarness.kind);
    expect(page.months.size.height, greaterThan(5 * DsSize.gridRow));
    await page.monthActions.ensureVisible();
    expect(page.monthActions.action('manual'), isShown);
  });

  testWidgets('a month not closed yet shows its preliminary assessment — the '
      'closing step on the books as they are now — and what the books lack; '
      'the months after the working one are not assessed', (tester) async {
    final previewed = <String>[];
    final app = await _pump(
      tester,
      {'2026-11': _november},
      previews: {'2026-12': _decemberPreview},
      workingPeriod: '2026-12',
      previewed: previewed,
      accountingStart: '2026-11-01',
    );
    final page = app.harness(DiiaCityCompliancePageHarness.kind);
    // Closed November keeps its record; months before the start of accounting
    // and the closed month are not assessed again.
    expect(previewed, ['2026-12']);
    expect(page.months.cell(10, 'Стан').text, 'не виконано');
    expect(page.months.cell(11, 'Стан').text, 'попередньо: не виконано');
    expect(
      page.months.cell(11, 'За нарахуваннями, €').text,
      matches(RegExp(r'^1.182,57$')),
    );
    expect(page.months.cell(11, 'Спеціалістів').text, '9');
    expect(page.months.cell(11, 'Винагорода').text, 'ні');
    expect(page.months.cell(11, 'Кількість').text, 'так');
    expect(
      page.months.cell(11, 'Донар. ПДФО').text,
      matches(RegExp(r'^66.690,00$')),
    );
    expect(
      page.months.cell(11, 'Донар. ЄСВ').text,
      matches(RegExp(r'^95.738,94$')),
    );

    await page.months.select(11);
    expect(
      page.details,
      showsTextContaining(
        'Грудень 2026: попередня оцінка за даними обліку зараз — місяць ще '
        'не закрито, проводок донарахувань немає',
      ),
    );
    expect(page.details, showsTextContaining('менша за 1 200 €'));
    expect(
      page.details,
      showsTextContaining('акта за грудень 2026 ще немає: Гіг-контракт № 7'),
    );
    expect(page.details, isNot(showsTextContaining('не перевірено')));
  });

  testWidgets('the preliminary assessment follows the books: a document '
      'assesses the month again, a sort of a table (`uiPrefs`) or a sign-in '
      'does not run the closing step again', (tester) async {
    final previewed = <String>[];
    final app = await _pump(
      tester,
      {'2026-11': _november},
      previews: {'2026-12': _decemberPreview},
      workingPeriod: '2026-12',
      previewed: previewed,
      accountingStart: '2026-11-01',
    );
    final page = app.harness(DiiaCityCompliancePageHarness.kind);
    expect(previewed, ['2026-12']);
    JsonMap change(String entity) => {
      'entity': entity,
      'id': 'x',
      'action': 'CHANGED',
    };
    app.feed.push(change('UI_PREFS'));
    app.feed.push(change('SESSION'));
    await page.settle();
    expect(previewed, ['2026-12']);
    app.feed.push(change('DOCUMENT'));
    await page.settle();
    expect(previewed, ['2026-12', '2026-12']);
  });

  testWidgets('the month of the business date is assessed even when the '
      'working month is the previous one, closed (demo base: November '
      'closed, December open)', (tester) async {
    final previewed = <String>[];
    final app = await _pump(
      tester,
      {'2026-11': _november},
      previews: {'2026-12': _decemberPreview},
      today: '2026-12-04',
      previewed: previewed,
      accountingStart: '2026-11-01',
    );
    final page = app.harness(DiiaCityCompliancePageHarness.kind);
    expect(previewed, ['2026-12']);
    expect(page.months.cell(11, 'Стан').text, 'попередньо: не виконано');
  });

  testWidgets('a month without accruals yet stays «не перевірено» and names '
      'what the books lack', (tester) async {
    final app = await _pump(
      tester,
      {},
      previews: {
        '2026-11': {
          'diagnostics': <Object?>[],
          'missing': [
            'Пільгових нарахувань за листопад 2026 ще немає (працівників — '
                '9): Андрієнко Андрій Андрійович',
          ],
        },
      },
    );
    final page = app.harness(DiiaCityCompliancePageHarness.kind);
    expect(page.months.cell(10, 'Стан').text, 'не перевірено');
    await page.months.select(10);
    expect(
      page.details,
      showsTextContaining('Пільгових нарахувань за листопад 2026 ще немає'),
    );
  });

  test('the state of a month', () {
    DiiaCityCompliance of(Object? j) =>
        DiiaCityCompliance.fromJson(Period(2026, 11), j);
    expect(ComplianceState.of(of(null)), ComplianceState.unchecked);
    expect(
      ComplianceState.of(of({'checked': false})),
      ComplianceState.unchecked,
    );
    expect(
      ComplianceState.of(of({..._november, 'checked': true})),
      ComplianceState.failed,
    );
    expect(ComplianceState.of(of(_november)), ComplianceState.failed);
    expect(ComplianceState.of(of(_october)), ComplianceState.met);
    expect(
      ComplianceState.of(of({..._october, 'compliant': false})),
      ComplianceState.transition,
    );
    expect(
      ComplianceState.of(
        of({'avgPayOk': false, 'headcountOk': true, 'manual': true}),
      ),
      ComplianceState.manualFailed,
    );
    expect(ComplianceState.failed.tone, StatusTone.error);
    expect(
      ComplianceState.of(of(_decemberPreview)),
      ComplianceState.preliminaryFailed,
    );
    expect(
      ComplianceState.of(of({..._decemberPreview, 'compliant': true})),
      ComplianceState.preliminaryMet,
    );
    expect(
      ComplianceState.of(
        of({
          ..._decemberPreview,
          'compliant': true,
          'avgPayOk': true,
          'headcountOk': false,
          'transition': true,
        }),
      ),
      ComplianceState.preliminaryMet,
    );
    // Nothing is accrued yet, so there are no marks to show.
    expect(
      ComplianceState.of(of({'preliminary': true, 'checked': false})),
      ComplianceState.unchecked,
    );
    expect(ComplianceState.preliminaryFailed.tone, StatusTone.warning);
  });

  testWidgets('the surcharges are in the window on 1440×900 and 1920×1080; '
      'a window narrower than the table puts them first, the rest scrolls '
      'with ← → and shows its thumb', (tester) async {
    final app = await _pump(tester, {
      '2026-10': _october,
      '2026-11': _november,
    });
    final page = app.harness(DiiaCityCompliancePageHarness.kind);
    for (final size in const [
      Size(1280, 700),
      Size(1440, 900),
      Size(1920, 1080),
    ]) {
      tester.view.physicalSize = size;
      await tester.pumpAndSettle();
      final table = page.months;
      for (final column in const ['Донар. ПДФО', 'Донар. ЄСВ']) {
        final cell = table.cell(10, column);
        expect(
          cell.rect.right,
          lessThanOrEqualTo(table.rect.right),
          reason: '$size $column',
        );
      }
      expect(
        table.cell(10, 'Донар. ЄСВ').text,
        matches(RegExp(r'^18.790,64$')),
      );
      // The table takes the whole width of the page: its sheet lies at the
      // margins of a page.
      expect(
        table.rect.right,
        app.shell.pageRect.right - GridSheet.underToolbar.right,
      );
    }
    // A wide window shows every column in order, without scrolling.
    expect(page.months.scrollsHorizontally, isFalse);
    expect(page.months.shownNames, page.months.columns);

    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    final table = page.months;
    expect(table.scrollsHorizontally, isTrue);
    expect(table.showsHorizontalThumb, isTrue);
    expect(table.shownNames.take(4), [
      'Місяць',
      'Стан',
      'Донар. ПДФО',
      'Донар. ЄСВ',
    ]);
    final last = table.shownNames.last;
    expect(table.cell(10, last).rect.right, greaterThan(table.rect.right));
    await table.focus();
    // → moves the column of the cursor, the columns follow it:
    // to the last one
    for (var i = 0; i < 20; i++) {
      await app.screen.keys.arrowRight();
    }
    expect(table.horizontalOffset, greaterThan(0));
    expect(
      table.cell(10, last).rect.right,
      lessThanOrEqualTo(table.rect.right),
    );
    // The selection stays on its row; ← goes back.
    await app.screen.keys.home();
    for (var i = 0; i < 20; i++) {
      await app.screen.keys.arrowLeft();
    }
    expect(table.horizontalOffset, 0);
  });
}
