import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/hr/vacation_schedule_page/vacation_schedule_page.dart';
import 'package:oblik/features/hr/year_strip.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_hr.dart';
import '../../../support/test_app.dart';
import '../hr_refusals.dart';
import 'vacation_schedule_page_harness.dart';

const _scheduleId = '0192f000-0000-7000-8000-000000000691';

JsonMap _row(String emp, String name, String start, String end, int days) => {
  'employee': emp,
  r'employee$': name,
  'vacationKind': 'ANNUAL',
  r'vacationKind$': 'Щорічна основна',
  'plannedStart': start,
  'days': days,
  'plannedEnd': end,
  'notifyBy': '2026-02-16',
};

FakeRpc _rpc() {
  final rpc = hrRpc()
    ..on('doc.list', (p) {
      if ((p['types'] as List?)?.contains('hr.vacation_schedule') ?? false) {
        expect(p['where'], {
          'year': {'eq': 2026},
        });
        return page([
          {
            'id': _scheduleId,
            'type': 'hr.vacation_schedule',
            'number': 'ГВ-000001',
            'date': '2026-01-05',
            'status': 'POSTED',
            'deletionMark': false,
          },
        ]);
      }
      return page(const []);
    })
    ..onValue('doc.get', {
      'id': _scheduleId,
      'type': 'hr.vacation_schedule',
      'org': orgId,
      'number': 'ГВ-000001',
      'date': '2026-01-05',
      'status': 'POSTED',
      'version': 2,
      'header': {'year': 2026},
      'tables': {
        'rows': [
          _row(
            hrEmp1,
            'Коваленко Ірина Петрівна',
            '2026-03-02',
            '2026-03-15',
            14,
          ),
          _row(
            hrEmp1,
            'Коваленко Ірина Петрівна',
            '2026-03-10',
            '2026-03-19',
            10,
          ),
          _row(hrEmp2, 'Шевчук Олег Іванович', '2026-07-06', '2026-07-19', 14),
        ],
      },
    })
    ..onValue('report.run', {
      'title': 'Виконання графіка відпусток',
      'columns': <Object?>[],
      'rows': [
        {
          'cells': {
            'name': 'Шевчук Олег Іванович',
            'plannedStart': '2026-07-06',
            'factStart': '2026-07-13',
            'factDays': 14,
            'state': 'moved',
            'stateLabel': 'перенесено',
          },
        },
      ],
    });
  return rpc;
}

void main() {
  test('markConflicts marks overlapping rows of one employee', () {
    final lines = markConflicts([
      VacationPlanLine(
        doc: 'd',
        docNumber: '1',
        row: _row('a', 'A', '2026-03-02', '2026-03-15', 14),
      ),
      VacationPlanLine(
        doc: 'd',
        docNumber: '1',
        row: _row('a', 'A', '2026-03-15', '2026-03-20', 6),
      ),
      VacationPlanLine(
        doc: 'd',
        docNumber: '1',
        row: _row('b', 'B', '2026-03-02', '2026-03-15', 14),
      ),
    ]);
    expect([for (final l in lines) l.conflict], [true, true, false]);
  });

  testWidgets('rows of the year with facts, overlaps and the strip', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/vacation-schedule?year=2026',
    );
    final page = app.harness(VacationSchedulePageHarness.kind);
    expect(app.screen, showsText('Графік відпусток на 2026 рік'));
    // A year has no thousands: «2026», not «2 026».
    expect(page.yearField.text, '2026');
    expect(
      rpc.lastParams('report.run')['code'],
      'hr.vacation_schedule_progress',
    );
    expect(app.screen, showsText('Перетини: 2'));
    expect(app.screen, showsText('перетин дат', times: 2));
    expect(app.screen, showsText('13.07.2026, 14 дн.'));
    final pill = page.pill('перенесено');
    expect(pill.tone, StatusTone.info);
    final strip = page.strip(hrEmp2, '2026-07-06');
    expect(
      [for (final s in strip.spans) s.kind],
      [YearSpanKind.planned, YearSpanKind.actual],
    );
    expect(strip.spans.last.to, '2026-07-26');

    // Ins on the third row: a vacation by the plan.
    await page.keys.send(LogicalKeyboardKey.end);
    await page.keys.insertRow();
    expect(rpc.lastParams('doc.new')['type'], 'hr.vacation');
    // The planned values go through the server before the form.
    final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
    expect(asJsonMap(sent['header'])['startDate'], '2026-07-06');
    final top = app.router.routerDelegate.currentConfiguration.last;
    final doc = (top as ImperativeRouteMatch).matches.extra! as Document;
    expect(doc.header['employee'], hrEmp2);
    expect(doc.header['startDate'], '2026-07-06');
    expect(doc.header['endDate'], '2026-07-19');
    expect(doc.header['days'], 14);
  });

  testWidgets('a refused report of the progress is in sight: the rows show '
      'the plan and the banner says why', (tester) async {
    final rpc = _rpc()
      ..onError(
        'report.run',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Не заповнено поле «Рік»',
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/vacation-schedule?year=2026',
    );
    final page = app.harness(VacationSchedulePageHarness.kind);
    final banner = page.progressError;
    expect(banner.tone, StatusTone.error);
    expect(banner.message, contains('лише план'));
    expect(banner.message, contains('Не заповнено поле «Рік»'));
    // The plan is still there, without the facts.
    expect(app.screen, showsText('Шевчук Олег Іванович'));
    expect(app.screen, hidesText('13.07.2026, 14 дн.'));
  });

  testWidgets('a formed report of the progress: no banner', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/hr/vacation-schedule?year=2026',
    );
    final page = app.harness(VacationSchedulePageHarness.kind);
    expect(page.has(NoticeBannerHarness.kind), isFalse);
  });

  testWidgets('without a schedule «Створити графік» fills a new one', (
    tester,
  ) async {
    final rpc = hrRpc()
      ..on('hr.vacationSchedule.fill', (p) => asJsonMap(p['doc']));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/vacation-schedule?year=2027',
    );
    expect(app.screen, showsText('Графіка на 2027 рік ще немає'));
    await app.harness(VacationSchedulePageHarness.kind).createButton.tap();
    final filled = asJsonMap(rpc.lastParams('hr.vacationSchedule.fill')['doc']);
    expect(asJsonMap(filled['header'])['year'], 2027);
    expect(app.location, '/documents/new/hr.vacation_schedule');
  });

  testWidgets('without «Створення» of a vacation «Оформити відпустку» and Ins '
      'are disabled with the reason', (tester) async {
    final reason = noCreateOf('Відпустка');
    final rpc = refuseCreate(_rpc(), {'hr.vacation': reason});
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/vacation-schedule?year=2026',
    );
    final page = app.harness(VacationSchedulePageHarness.kind);
    expect(page.vacationButton.isEnabled, isFalse);
    expect(page.vacationButton.tooltip, contains(reason));
    await page.keys.send(LogicalKeyboardKey.end);
    await page.keys.insertRow();
    expect(app.screen, showsText(reason));
    expect(rpc.calls.where((c) => c.method == 'doc.new'), isEmpty);
  });

  testWidgets('without «Створення» of a schedule «Створити графік» is '
      'disabled with the reason', (tester) async {
    final reason = noCreateOf('Графік відпусток');
    final rpc = refuseCreate(hrRpc(), {'hr.vacation_schedule': reason});
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/vacation-schedule?year=2027',
    );
    final page = app.harness(VacationSchedulePageHarness.kind);
    expect(page.createButton.isEnabled, isFalse);
    expect(page.createButton.tooltip, contains(reason));
    expect(rpc.calls.where((c) => c.method == 'doc.new'), isEmpty);
  });
}
