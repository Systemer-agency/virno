import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/regforms/regforms_calendar.dart';
import 'package:oblik/features/regforms/regforms_calendar_page/regforms_calendar_page.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'regforms_calendar_page_harness.dart';

/// The calendar of scenario `regforms/reporting-calendar` on 04.12.2026.
FakeRpc _rpc() {
  final rpc = standardRpc();
  rpc.onValue('regforms.calendar.list', [
    {
      'kind': 'PAY',
      'form': 'J0200126',
      'title': 'ПДВ',
      'period': '2026-10',
      'periodLabel': 'жовтень 2026',
      'due': '2026-11-30',
      'state': 'OVERDUE',
      'stateLabel': 'прострочено',
      'tax': 'vat',
      'accrued': '200.00',
      'paid': '150.00',
      'balance': '50.00',
    },
    {
      'kind': 'FILE',
      'form': 'S0301016',
      'title': '№ 1-ПВ (місячна) «Звіт із праці»',
      'period': '2026-11',
      'periodLabel': 'листопад 2026',
      'due': '2026-12-07',
      'state': 'NOT_EXPORTED',
      'stateLabel': 'не вивантажено',
      'note': 'Не пізніше 7-го числа місяця, наступного за звітним',
      'switchable': true,
    },
    {
      'kind': 'FILE',
      'form': 'J0200126',
      'title': 'Податкова декларація з податку на додану вартість',
      'period': '2026-11',
      'periodLabel': 'листопад 2026',
      'due': '2026-12-21',
      'state': 'EXPORTED',
      'stateLabel': 'XML вивантажено',
      'filing': {
        'form': 'J0200126',
        'period': '2026-11',
        'state': 'EXPORTED',
        'stateLabel': 'XML вивантажено',
        'exportedOn': '2026-12-03',
        'filings': 1,
      },
    },
  ]);
  rpc.onValue('regforms.filing.set', {
    'form': 'S0301016',
    'period': '2026-11',
    'state': 'FILED',
    'stateLabel': 'подано',
    'filedOn': '2026-12-04',
    'filedBy': 'MARK',
    'marked': true,
    'filings': 1,
  });
  rpc.onValue('regforms.calendar.setFormFiled', {
    'form': 'S0301016',
    'files': false,
  });
  return rpc;
}

void main() {
  testWidgets('the calendar shows the reports and the taxes with their '
      'states and sums', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/regforms/calendar');
    expect(rpc.lastParams('regforms.calendar.list'), {'org': orgId});
    final calendar = app.harness(RegformsCalendarPageHarness.kind);
    expect(calendar.table, isShown);
    expect(calendar.table.rowCount, 3);
    expect(app.screen, showsText('Календар звітності', times: null));
    expect(app.screen, showsText('07.12.2026'));
    expect(app.screen, showsText('не вивантажено'));
    expect(app.screen, showsText('XML вивантажено'));
    expect(app.screen, showsText('прострочено'));
    expect(calendar.overdue, showsText('Прострочено: 1'));
    expect(calendar.table.columns, [
      'Строк',
      'Що',
      'Звіт або податок',
      'Період',
      'Нараховано',
      'Сплачено',
      'До сплати',
      'Стан',
    ]);
  });

  testWidgets('Ctrl+Enter marks the selected report filed by one press', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/regforms/calendar');
    final calendar = app.harness(RegformsCalendarPageHarness.kind);
    // A payment has nothing to mark.
    await calendar.table.row(0).select();
    expect(calendar.filedButton.isEnabled, isFalse);
    // 1-ПВ: one press
    await calendar.table.row(1).select();
    expect(calendar.filedButton.isEnabled, isTrue);
    await calendar.table.ctrl(LogicalKeyboardKey.enter);
    expect(rpc.lastParams('regforms.filing.set'), {
      'org': orgId,
      'form': 'S0301016',
      'period': '2026-11',
      'filed': true,
    });
    // The calendar is read again.
    expect(rpc.count('regforms.calendar.list'), greaterThan(1));
  });

  testWidgets('Ctrl+Enter on an overdue report of a past month asks first: '
      'once marked, its row leaves the calendar', (tester) async {
    final rpc = standardRpc();
    rpc.onValue('regforms.calendar.list', [
      {
        'kind': 'FILE',
        'form': 'J0200126',
        'title': 'Податкова декларація з податку на додану вартість',
        'period': '2026-08',
        'periodLabel': 'серпень 2026',
        'due': '2026-09-21',
        'state': 'OVERDUE',
        'stateLabel': 'прострочено',
      },
    ]);
    rpc.onValue('regforms.filing.set', {
      'form': 'J0200126',
      'period': '2026-08',
      'state': 'FILED',
      'stateLabel': 'подано',
      'filings': 1,
    });
    final app = await pumpApp(tester, rpc, location: '/regforms/calendar');
    final calendar = app.harness(RegformsCalendarPageHarness.kind);
    await calendar.table.row(0).select();
    await calendar.table.ctrl(LogicalKeyboardKey.enter);
    final question = app.screen.first(ConfirmDialogHarness.kind);
    expect(question, showsTextContaining('рядок зникне з календаря'));
    expect(rpc.count('regforms.filing.set'), 0);
    await question.cancel();
    expect(rpc.count('regforms.filing.set'), 0);

    await calendar.table.ctrl(LogicalKeyboardKey.enter);
    await app.screen.first(ConfirmDialogHarness.kind).confirmButton.tap();
    expect(rpc.lastParams('regforms.filing.set'), {
      'org': orgId,
      'form': 'J0200126',
      'period': '2026-08',
      'filed': true,
    });
  });

  testWidgets('Ctrl+Enter on a report marked filed takes the mark off; a '
      'report with the receipt «прийнято» keeps its state', (tester) async {
    final rpc = standardRpc();
    rpc.onValue('regforms.calendar.list', [
      {
        'kind': 'FILE',
        'form': 'S0301016',
        'title': '№ 1-ПВ (місячна) «Звіт із праці»',
        'period': '2026-11',
        'periodLabel': 'листопад 2026',
        'due': '2026-12-07',
        'state': 'FILED',
        'stateLabel': 'подано',
        'filing': {
          'form': 'S0301016',
          'period': '2026-11',
          'state': 'FILED',
          'stateLabel': 'подано',
          'filedOn': '2026-12-04',
          'filedBy': 'MARK',
          'marked': true,
          'filings': 1,
        },
        'switchable': true,
      },
      {
        'kind': 'FILE',
        'form': 'J0200126',
        'title': 'Податкова декларація з податку на додану вартість',
        'period': '2026-10',
        'periodLabel': 'жовтень 2026',
        'due': '2026-12-01',
        'state': 'FILED',
        'stateLabel': 'подано',
        'filing': {
          'form': 'J0200126',
          'period': '2026-10',
          'state': 'FILED',
          'stateLabel': 'подано',
          'filedOn': '2026-11-18',
          'receipt': '9200000010',
          'filedBy': 'EXPORT',
          'filings': 1,
        },
      },
    ]);
    rpc.onValue('regforms.filing.set', {
      'form': 'S0301016',
      'period': '2026-11',
      'state': 'NOT_FILED',
      'stateLabel': 'не подано',
      'filings': 0,
    });
    final app = await pumpApp(tester, rpc, location: '/regforms/calendar');
    final calendar = app.harness(RegformsCalendarPageHarness.kind);
    await calendar.table.row(0).select();
    expect(calendar.filedButton, showsText('Зняти позначку «подано»'));
    expect(calendar.filedButton.tooltip, contains('(Ctrl+Enter)'));
    expect(
      calendar.details,
      showsText('подано, 04.12.2026, позначка бухгалтера'),
    );
    // Removing the mark asks for confirmation first, as the «Стан подання»
    // strip does.
    await calendar.table.ctrl(LogicalKeyboardKey.enter);
    final question = app.screen.byKey(
      ConfirmDialogHarness.kind,
      const Key('regforms-filing-unmark-confirm'),
    );
    expect(question, isShown);
    await question.cancel();
    expect(rpc.count('regforms.filing.set'), 0);
    await calendar.table.ctrl(LogicalKeyboardKey.enter);
    await app.screen
        .byKey(
          ConfirmDialogHarness.kind,
          const Key('regforms-filing-unmark-confirm'),
        )
        .confirmButton
        .tap();
    expect(rpc.lastParams('regforms.filing.set'), {
      'org': orgId,
      'form': 'S0301016',
      'period': '2026-11',
      'filed': false,
    });
    // A row filed with a receipt in the journal has nothing to mark and nothing
    // to remove.
    await calendar.table.row(1).select();
    expect(calendar.filedButton.isEnabled, isFalse);
    expect(
      calendar.details,
      showsText(
        'подано, 18.11.2026, квитанція № 9200000010, квитанція до '
        'вивантаженого XML',
      ),
    );
    final calls = rpc.count('regforms.filing.set');
    await calendar.table.ctrl(LogicalKeyboardKey.enter);
    expect(rpc.count('regforms.filing.set'), calls);
  });

  testWidgets(
    'Enter on a line opens the package of its form in «Регламентована '
    'звітність»',
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/regforms/calendar');
      final calendar = app.harness(RegformsCalendarPageHarness.kind);
      await calendar.table.row(1).select();
      await calendar.table.keys.enter();
      expect(app.location, '/regforms?form=S0301016&period=2026-11');
    },
  );

  testWidgets('a form of Держстат is switched off for the organization; a '
      'form of ДПС is not', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/regforms/calendar');
    final calendar = app.harness(RegformsCalendarPageHarness.kind);
    await calendar.table.row(2).select();
    expect(calendar.formOffButton.isEnabled, isFalse);
    await calendar.table.row(1).select();
    expect(calendar.formOffButton.isEnabled, isTrue);
    await calendar.formOffButton.tap();
    expect(rpc.lastParams('regforms.calendar.setFormFiled'), {
      'org': orgId,
      'form': 'S0301016',
      'files': false,
    });
  });

  test('Enter opens the package of the report or of the return of the tax', () {
    final report = RegCalendarLine.fromJson(const {
      'kind': 'FILE',
      'form': 'S0301016',
      'period': '2026-11',
      'due': '2026-12-07',
      'state': 'FILED',
    });
    expect(regCalendarTarget(report), '/regforms?form=S0301016&period=2026-11');
    expect(report.done, isTrue);
    final pay = RegCalendarLine.fromJson(const {
      'kind': 'PAY',
      'form': 'J0200126',
      'period': '2026-11',
      'due': '2026-12-30',
      'state': 'EXPECTED',
      'tax': 'vat',
      'balance': '300.00',
    });
    // The tax amount comes from its return, so Enter opens the form's package.
    expect(regCalendarTarget(pay), '/regforms?form=J0200126&period=2026-11');
    expect(pay.done, isFalse);
    expect(regformCalendarStateOf('OVERDUE').tone, StatusTone.error);
    expect(regformCalendarStateOf('NOT_FILED').tone, StatusTone.neutral);
  });
}
