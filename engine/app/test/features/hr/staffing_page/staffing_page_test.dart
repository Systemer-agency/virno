import 'dart:ui' show Size;

import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_hr.dart';
import '../../../support/test_app.dart';
import '../hr_refusals.dart';
import 'staffing_page_harness.dart';

void main() {
  testWidgets('without «Створення» of a hire and of a staffing table their '
      'buttons and Ins are disabled with the reason', (tester) async {
    final noHire = noCreateOf('Прийняття на роботу');
    final noSchedule = noCreateOf('Штатний розпис');
    final rpc = refuseCreate(hrRpc(), {
      'hr.hire': noHire,
      'hr.staff_schedule': noSchedule,
    });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/staffing?date=2026-11-01',
    );
    final page = app.harness(StaffingPageHarness.kind);
    await page.positions.select(0);
    expect(page.hireButton.isEnabled, isFalse);
    expect(page.hireButton.tooltip, contains(noHire));
    expect(page.changeScheduleButton.isEnabled, isFalse);
    expect(page.changeScheduleButton.tooltip, contains(noSchedule));
    await app.screen.keys.insertRow();
    expect(app.screen, showsText(noHire));
    expect(rpc.calls.where((c) => c.method == 'doc.new'), isEmpty);
  });

  testWidgets('positions by division with vacancies highlighted', (
    tester,
  ) async {
    final rpc = hrRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/staffing?date=2026-11-01',
    );
    final page = app.harness(StaffingPageHarness.kind);

    expect(rpc.lastParams('hr.staffing.get'), {
      'org': orgId,
      'date': '2026-11-01',
    });
    expect(app.screen, showsText('Чинний розпис ШР-000001 з 01.11.2026'));
    final table = page.positions;
    // Names come with the rows (`division$`, `position$` of `hr.staffing.get`).
    expect(table, showsText('Бухгалтерія', times: 2));
    // The page does not list a catalog to name an id.
    expect(
      rpc.calls.where(
        (c) =>
            c.method == 'catalog.list' &&
            ['division', 'position'].contains(c.params['type']),
      ),
      isEmpty,
    );
    expect(table, showsText('1,5'));
    // The vacancy: a warning pill «Вакансія 0,5», the full position none.
    final pill = page.stateOf(hrPosAccountant);
    expect(pill.tone, StatusTone.warning);
    expect(pill.label, 'Вакансія 0,5');
    expect(page.stateOf(hrPosManager), isNotShown);
    expect(app.screen, showsText('Фонд: 47\u00a0000,00'));
    expect(app.screen, showsText('Вакантно: 0,5'));
    // The employees of the selected position appear below.
    expect(
      page.employeesOf(hrPosAccountant),
      showsText('Коваленко Ірина Петрівна'),
    );
  });

  // On a phone in landscape the pane is too low for both tables: a divider
  // would collapse the employees to their header with no way to open them. The
  // two tables share one scroll there; a phone in portrait and wider windows
  // keep the divider.
  testWidgets('a phone on its side: the positions and the employees in one '
      'scroll, each with its rows', (tester) async {
    final app = await pumpApp(
      tester,
      hrRpc(),
      location: '/hr/staffing?date=2026-11-01',
      window: WindowSize.phoneLandscape,
    );
    final page = app.harness(StaffingPageHarness.kind);
    expect(page.flow.exists, isTrue);
    expect(page.divider.exists, isFalse);
    final positions = page.positions.rect;
    expect(
      page.employeesRectOf(hrPosAccountant).top,
      greaterThanOrEqualTo(positions.bottom),
    );
    // In so low a window the page scrolls to the employees.
    await page.showEmployeesOf(hrPosAccountant);
    final employees = page.employeesOf(hrPosAccountant);
    expect(employees, showsText('Коваленко Ірина Петрівна'));
    // Each table keeps its header and three rows at least.
    final least = DsSize.gridHeader + 3 * DsSize.gridRow;
    expect(positions.height, greaterThanOrEqualTo(least));
    expect(employees.rect.height, greaterThanOrEqualTo(least));
  });

  for (final window in [WindowSize.phone, const Size(1280, 700)]) {
    testWidgets('${window.width.toInt()}×${window.height.toInt()}: the '
        'divider between the positions and the employees', (tester) async {
      final app = await pumpApp(
        tester,
        hrRpc(),
        location: '/hr/staffing?date=2026-11-01',
        window: window,
      );
      final page = app.harness(StaffingPageHarness.kind);
      expect(page.divider.exists, isTrue);
      expect(page.flow.exists, isFalse);
      expect(
        page.employeesOf(hrPosAccountant).rect.top,
        greaterThan(page.positions.rect.bottom),
      );
    });
  }

  testWidgets('Ins hires on the vacancy: division, position, salary, 0,5', (
    tester,
  ) async {
    final rpc = hrRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/staffing?date=2026-11-01',
    );
    await app.screen.keys.insertRow();

    expect(rpc.lastParams('doc.new'), {
      'type': 'hr.hire',
      'org': orgId,
      'date': '2026-11-01',
    });
    // The values of the vacancy go through the server before reaching the form.
    final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
    expect(asJsonMap(sent['header'])['position'], hrPosAccountant);
    expect(app.location, '/documents/new/hr.hire');
    final top = app.router.routerDelegate.currentConfiguration.last;
    final doc = (top as ImperativeRouteMatch).matches.extra! as Document;
    expect(doc.header['position'], hrPosAccountant);
    expect(doc.header[r'position$'], 'Бухгалтер');
    expect(doc.header['division'], hrDivision);
    expect(doc.header['salary'], '18000.00');
    expect(doc.header['workRate'], '0.5');
    expect(doc.header['startDate'], '2026-11-01');
  });

  testWidgets('a full position cannot be hired on', (tester) async {
    final rpc = hrRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/hr/staffing?date=2026-11-01',
    );
    final page = app.harness(StaffingPageHarness.kind);
    await page.keys.arrowDown();
    expect(page.hireButton.look, ButtonLook.filled);
    expect(page.hireButton.isEnabled, isFalse);
    // Enter goes to the employees of the position, and Enter there opens the
    // file.
    await page.keys.enter();
    await page.keys.enter();
    expect(rpc.lastParams('hr.personalCard.get')['employee'], hrEmp2);
  });
}
