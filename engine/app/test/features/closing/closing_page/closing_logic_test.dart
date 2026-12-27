import 'package:flutter/widgets.dart' show IconData;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/plural.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/closing/closing_api.dart';
import 'package:oblik/features/closing/closing_models.dart';
import 'package:oblik/features/closing/closing_plan.dart';
import 'package:oblik/features/closing/closing_page/closing_page.dart';
import 'package:oblik/features/closing/closing_routes.dart';
import 'package:oblik/features/closing/closing_steps_view.dart';
import 'package:oblik/features/closing/diagnostic_view.dart';
import 'package:oblik/shell/routes.dart';

import '../../../support/fixtures.dart';
import '../closing_fixtures.dart';

void main() {
  test('a skipped check has passed, with the check mark; a skipped step that '
      'writes had no data and gets a dash', () {
    ClosingStepState step(String status, {bool? check}) =>
        ClosingStepState.fromJson({
          'code': 'probe',
          'status': status,
          'check': ?check,
        });
    (String, IconData, StatusTone) look(ClosingStepState s) =>
        (s.statusLabel, stepStatusIcon(s), stepStatusTone(s));
    expect(look(step('SKIPPED', check: true)), (
      'Без зауважень',
      DsIcons.check,
      StatusTone.success,
    ));
    // The server names only the checks.
    expect(look(step('SKIPPED')), (
      'Немає даних',
      DsIcons.remove,
      StatusTone.neutral,
    ));
    for (final check in [true, false]) {
      expect(look(step('DONE', check: check)).$1, 'Виконано');
      expect(look(step('PENDING', check: check)).$1, 'Не виконано');
      expect(look(step('ERROR', check: check)).$1, 'Помилка');
    }
  });

  group('parsing', () {
    test('closing.month.list is completed to twelve months in order', () {
      final s = ClosingYearStatus.fromJson(
        2026,
        compactStatus(statusMarchOpen()),
      );
      expect(s.months, hasLength(12));
      expect(
        [for (final m in s.months) m.period.toString()],
        [for (var m = 1; m <= 12; m++) '2026-${m.toString().padLeft(2, '0')}'],
      );
      expect(s.months[0].status, ClosingMonthStatus.closed);
      expect(s.months[0].lockDate, '2026-01-31');
      expect(s.months[2].status, ClosingMonthStatus.open);
      expect(s.months[3].status, ClosingMonthStatus.open);
      expect(s.months[3].steps, isEmpty);
      expect(s.counts.closed, 2);
      expect(s.counts.accounting, 12);
      expect(closedCountText(s), 'Закрито 2 з 12 місяців');
      // Stale months are reported beside the closed ones.
      final stale = ClosingYearStatus.fromJson(
        2026,
        compactStatus({
          'months': [
            for (var m = 1; m <= 12; m++)
              monthJson(
                '2026-${m.toString().padLeft(2, '0')}',
                'NEEDS_RECLOSE',
              ),
          ],
        }),
      );
      expect(
        closedCountText(stale),
        'Закрито 0 з 12 місяців · потребує перезакриття 12',
      );
      expect(s.lastClosed!.period, Period(2026, 2));
    });

    test('months of another year in the response are ignored', () {
      final s = ClosingYearStatus.fromJson(
        2026,
        compactStatus({
          'months': [monthJson('2025-12', 'CLOSED')],
        }),
      );
      expect(s.counts.closed, 0);
      expect(s.lastClosed, isNull);
    });

    test('steps, diagnostics and counts of a month', () {
      final march = ClosingYearStatus.fromJson(
        2026,
        statusMarchOpen(),
      ).month(Period(2026, 3));
      expect(march.steps.map((s) => s.status), [
        ClosingStepStatus.skipped,
        ClosingStepStatus.done,
        ClosingStepStatus.error,
        ClosingStepStatus.done,
        ClosingStepStatus.pending,
      ]);
      final error = march.steps[2].diagnostics.single;
      expect(error.severity, DiagnosticSeverity.error);
      expect(error.cause, startsWith('Стаття'));
      expect(error.link, isA<DocumentDrill>());
      // 1 info (fx) + 1 error (overhead) + 1 warning (vat).
      final c = march.counts;
      expect((c.errors, c.warnings, c.infos), (1, 1, 1));
      expect(c.summary, '1 помилка, 1 попередження, 1 повідомлення');
      expect(march.hasErrors, isTrue);
    });

    test('unknown wire values fall back safely', () {
      expect(closingMonthStatusOf('archived'), ClosingMonthStatus.open);
      expect(
        closingMonthStatusOf('NEEDS_RECLOSE'),
        ClosingMonthStatus.needsReclose,
      );
      expect(
        ClosingStepState.fromJson({'code': 'x'}).status,
        ClosingStepStatus.pending,
      );
      expect(
        ClosingStepDef.fromJson({'code': 'x', 'scope': 'QUARTER_END'}).scope,
        ClosingStepScope.quarterEnd,
      );
      expect(ClosingStepScope.parse('YEAR_END'), ClosingStepScope.yearEnd);
      expect(ClosingStepScope.parse('NEW_SCOPE'), isNull);
      expect(
        ClosingStepDef.fromJson({'code': 'x'}).scope,
        ClosingStepScope.everyMonth,
      );
    });

    test('diagnostics: errors first, then warnings, then information — by '
        'meaning, not by the order of the values of the server', () {
      Diagnostic d(DiagnosticSeverity s, String code) =>
          Diagnostic(severity: s, code: code, message: code);
      final sorted = DiagnosticList.sorted([
        d(DiagnosticSeverity.info, 'i1'),
        d(DiagnosticSeverity.error, 'e1'),
        d(DiagnosticSeverity.warning, 'w1'),
        d(DiagnosticSeverity.info, 'i2'),
        d(DiagnosticSeverity.error, 'e2'),
      ]);
      expect([for (final x in sorted) x.code], ['e1', 'e2', 'w1', 'i1', 'i2']);
    });

    test('run result sums movements and counts statuses', () {
      final r = ClosingRunResult.fromJson(runResult());
      // 0 + 2 + 3 = 5 movements.
      expect(r.movements, 5);
      expect(r.countOf(ClosingStepStatus.done), 2);
      expect(r.countOf(ClosingStepStatus.skipped), 1);
      expect(r.hasErrors, isFalse);
      expect(
        runSummary(r),
        'Кроків: 3 · виконано 2 · пропущено 1 · проводок 5 · '
        'рухів регістрів 0',
      );
      final failed = ClosingRunResult.fromJson(runResult(error: true));
      // 0 + 2 + 0 = 2 movements, one step with error.
      expect(failed.movements, 2);
      expect(failed.hasErrors, isTrue);
      expect(
        runSummary(failed),
        'Кроків: 3 · виконано 1 · пропущено 1 · з помилкою 1 · '
        'проводок 2 · рухів регістрів 0',
      );
    });

    test('closeYear checks are part of the counts', () {
      final r = ClosingRunResult.fromJson({
        'steps': <Object?>[],
        'checks': [vatWarning, overheadError],
      });
      expect(r.checks, hasLength(2));
      expect(r.counts.errors, 1);
      expect(r.counts.warnings, 1);
      expect(r.hasErrors, isTrue);
    });

    test('step label: server label, then meta, then code', () {
      final meta = {
        'assets.depreciation': const ClosingStepDef(
          code: 'assets.depreciation',
          label: 'Амортизація',
        ),
      };
      expect(
        const ClosingStepState(
          code: 'assets.depreciation',
          label: 'Своя',
        ).displayLabel(meta),
        'Своя',
      );
      expect(
        const ClosingStepState(code: 'assets.depreciation').displayLabel(meta),
        'Амортизація',
      );
      expect(const ClosingStepState(code: 'x').displayLabel(meta), 'x');
    });
  });

  group('the answer of a closing names the month', () {
    final month = ClosingMonth.fromJson(
      monthDetail({
        ...monthJson('2026-03', 'CLOSED'),
        'steps': (runResult()['steps'] as List<Object?>),
      }),
    );
    test('a closed month takes its steps from closing.month.get', () {
      final r = ClosingRunResult.fromJson({
        'period': '2026-03',
        'closed': true,
        'status': 'CLOSED',
        'notices': <Object?>[],
      }).withMonth(month);
      expect(r.closed, isTrue);
      expect(
        [for (final s in r.steps) s.code],
        [
          'fx_revaluation',
          'assets.depreciation',
          'closing.overhead_allocation',
        ],
      );
      expect(r.entries, 5);
    });

    test('a failed re-closing of a closed month shows the errors it '
        'answered, not the kept closing', () {
      final r = ClosingRunResult.fromJson({
        'period': '2026-03',
        'closed': false,
        'status': 'CLOSED',
        'error': 'Березень 2026 не закрито',
        'notices': [
          {
            'field': 'closing.overhead_allocation',
            'message': 'Немає бази розподілу',
            'code': 'overhead_base_zero',
          },
        ],
      }).withMonth(month);
      expect(r.notClosed, isTrue);
      expect(r.steps, hasLength(1));
      expect(r.steps.single.code, 'closing.overhead_allocation');
      expect(r.steps.single.status, ClosingStepStatus.error);
      expect(r.steps.single.diagnostics.single.message, 'Немає бази розподілу');
    });

    test('a failed first closing shows the steps of its attempt', () {
      final attempt = ClosingMonth.fromJson(
        monthDetail({
          ...monthJson('2026-03', 'OPEN'),
          'failed': true,
          'steps': (runResult(error: true)['steps'] as List<Object?>),
        }),
      );
      final r = ClosingRunResult.fromJson({
        'period': '2026-03',
        'closed': false,
        'status': 'OPEN',
        'notices': [
          {'field': 'closing.overhead_allocation', 'message': 'помилка'},
        ],
      }).withMonth(attempt);
      expect(r.steps, hasLength(3));
    });
  });

  group('Ukrainian plurals', () {
    test('forms for 1, 2–4, 5–20, 21, 22, 25, 111, 112', () {
      String f(int n) => counted(n, 'помилка', 'помилки', 'помилок');
      expect(f(1), '1 помилка');
      expect(f(2), '2 помилки');
      expect(f(4), '4 помилки');
      expect(f(5), '5 помилок');
      expect(f(11), '11 помилок');
      expect(f(12), '12 помилок');
      expect(f(14), '14 помилок');
      expect(f(21), '21 помилка');
      expect(f(22), '22 помилки');
      expect(f(25), '25 помилок');
      expect(f(111), '111 помилок');
      expect(f(112), '112 помилок');
      expect(f(0), '0 помилок');
    });
  });

  group('sequencing', () {
    // The server's plan sets the order of the closing (engine closing/plan.rs):
    // the screen keeps no separate list of months.
    test('the plan of the server: its steps, its closings, its opening', () {
      final plan = ClosingPlan.fromJson({
        'period': '2026-12',
        'goal': 'CLOSE',
        'feasible': true,
        'label': 'Відкрити лютий, перезакрити січень і закрити 11 місяців',
        'code': 'CLOSE:2026-12;O2026-02;R2026-01',
        'steps': [
          {
            'kind': 'OPEN',
            'period': '2026-02',
            'label': 'Відкрити лютий 2026',
            'reopens': ['2026-02', '2026-03'],
            'reasonNeeded': 'Фінансову звітність подано',
          },
          {'kind': 'RECLOSE', 'period': '2026-01', 'label': 'Перезакрити'},
          {'kind': 'CLOSE', 'period': '2026-02', 'label': 'Закрити'},
        ],
      });
      expect(plan.steps.map((s) => s.kind), [
        ClosingPlanStepKind.open,
        ClosingPlanStepKind.reclose,
        ClosingPlanStepKind.close,
      ]);
      expect(plan.closes, [Period(2026, 1), Period(2026, 2)]);
      expect(plan.opening!.reopens, [Period(2026, 2), Period(2026, 3)]);
      expect(plan.reasonNeeded, 'Фінансову звітність подано');
    });

    test(
      'a plan runs while the server gives the next step, and stops',
      () async {
        ClosingPlanStep step(String p) => ClosingPlanStep(
          kind: ClosingPlanStepKind.close,
          period: Period.parse(p),
          label: p,
        );
        final plan = ClosingPlan(
          period: Period(2026, 3),
          goal: ClosingPlanGoal.close,
          steps: [step('2026-01'), step('2026-02'), step('2026-03')],
          feasible: true,
          label: 'Закрити 3 місяці',
          code: 't1',
        );
        final tokens = <String>[];
        PlanStepReport answer(String token) {
          tokens.add(token);
          final n = tokens.length;
          return PlanStepReport(
            step: plan.steps[n - 1],
            done: n,
            total: 3,
            next: n < 3 ? plan.steps[n] : null,
            code: n < 3 ? 't${n + 1}' : null,
          );
        }

        final all = await runPlan(plan, runStep: (t) async => answer(t));
        expect(tokens, ['t1', 't2', 't3']);
        expect(all.last.next, isNull);
        tokens.clear();
        final stopped = await runPlan(
          plan,
          runStep: (t) async => answer(t),
          stop: () => tokens.isNotEmpty,
        );
        expect(stopped, hasLength(1));
      },
    );

    test('period lists share the year', () {
      expect(
        periodList([Period(2026, 1), Period(2026, 2)]),
        'Січень, Лютий 2026',
      );
      expect(
        periodList([Period(2025, 12), Period(2026, 1)]),
        'Грудень 2025, Січень 2026',
      );
      expect(periodList(const []), '');
    });
  });

  group('links and parameters', () {
    test('report links get the closed month when they have no interval', () {
      const link = ReportDrill(
        code: 'account_card',
        params: {'account': '643'},
      );
      expect(
        linkLocation(link, period: Period(2026, 3)),
        '/reports/account_card?from=2026-03-01&to=2026-03-31&account=643&run=1',
      );
      const own = ReportDrill(
        code: 'inventory.stock_balance',
        params: {'date': '2026-02-28'},
      );
      expect(
        linkLocation(own, period: Period(2026, 3)),
        '/reports/inventory.stock_balance?date=2026-02-28&run=1',
      );
      expect(
        linkLocation(const DocumentDrill(id: invoiceId)),
        '/documents/$invoiceId',
      );
      expect(
        linkLocation(const CatalogDrill(type: 'item', id: itemChairId)),
        '/catalogs/item/$itemChairId',
      );
      // A step that needs a method of the policy links to the option.
      final policy = DrillTarget.fromJson({
        'kind': 'POLICY',
        'option': 'closing.doubtfulDebts.method',
      })!;
      expect(policy, isA<PolicyDrill>());
      expect(
        linkLocation(policy),
        AppRoutes.accountingPolicyOption('closing.doubtfulDebts.method'),
      );
      expect(linkLabel(policy), 'Відкрити облікову політику');
      expect(DrillTarget.fromJson({'kind': 'POLICY'}), isNull);
    });

    test('report parameters follow the report declaration', () {
      final tb = ReportMeta.fromJson(reportsMeta[0]);
      expect(periodReportParams(tb, Period(2026, 2)), {
        'from': '2026-02-01',
        'to': '2026-02-28',
      });
      final stock = ReportMeta.fromJson(reportsMeta[2]);
      expect(periodReportParams(stock, Period(2024, 2)), {
        'date': '2024-02-29',
      });
    });

    test('planned steps follow the scope of the month', () {
      final meta = [
        for (final j in closingStepsMeta) ClosingStepDef.fromJson(j),
      ]..sort((a, b) => a.order.compareTo(b.order));
      List<String> codes(int month) => [
        for (final s in plannedSteps(meta, Period(2026, month))) s.code,
      ];
      expect(codes(2), [
        'fx_revaluation',
        'assets.depreciation',
        'closing.overhead_allocation',
        'close_income_expense',
      ]);
      expect(codes(6), [
        'fx_revaluation',
        'assets.depreciation',
        'closing.overhead_allocation',
        'close_income_expense',
        'closing.profit_tax',
      ]);
      expect(codes(12).last, 'close_79');
      expect(
        plannedSteps(
          meta,
          Period(2026, 2),
        ).every((s) => s.status == ClosingStepStatus.pending),
        isTrue,
      );
    });

    test('closing locations', () {
      expect(closingLocation(), '/closing');
      expect(
        closingLocation(period: Period(2026, 3)),
        '/closing?period=2026-03',
      );
      expect(closingLocation(year: 2025), '/closing?year=2025');
    });
  });

  test('a reporting period covers its months', () {
    final jan = Period(2026, 1);
    final aug = Period(2026, 8);
    expect(reportPeriodCovers('2026-01', jan), isTrue);
    expect(reportPeriodCovers('2026-02', jan), isFalse);
    expect(reportPeriodCovers('2026-Q1', jan), isTrue);
    expect(reportPeriodCovers('2026-Q3', aug), isTrue);
    expect(reportPeriodCovers('2026-Q2', aug), isFalse);
    expect(reportPeriodCovers('2026-H1', aug), isFalse);
    expect(reportPeriodCovers('2026-9M', aug), isTrue);
    expect(reportPeriodCovers('2026-Y', aug), isTrue);
    expect(reportPeriodCovers('2025-Y', aug), isFalse);
    expect(reportPeriodCovers('бозна-що', aug), isFalse);
  });

  group('a month that has not begun or not ended: the server decides', () {
    const december =
        'Грудень 2026 ще не настав (сьогодні 13.11.2026): '
        'закриття записує амортизацію…';
    const year = '2026 рік ще не закінчився (сьогодні 13.11.2026)…';
    final status = ClosingYearStatus.fromJson(2026, {
      'months': [
        {
          'period': '2026-11',
          'status': 'OPEN',
          'availableActions': [
            {'id': 'preview', 'enabled': true},
            {'id': 'close', 'enabled': true},
            {'id': 'reopen', 'enabled': false, 'reason': 'не закрито'},
          ],
          'closeNotice':
              'Листопад 2026 ще не закінчився (сьогодні '
              '13.11.2026).',
        },
        {
          'period': '2026-12',
          'status': 'OPEN',
          'availableActions': [
            {'id': 'preview', 'enabled': true},
            {'id': 'close', 'enabled': false, 'reason': december},
          ],
        },
      ],
      'availableActions': [
        {'id': 'closeYear', 'enabled': false, 'reason': year},
      ],
    });

    test('December on 13 November cannot be closed, November can', () {
      expect(closeBlockedReason(status, Period(2026, 12)), december);
      expect(closeBlockedReason(status, Period(2026, 11)), isNull);
      // The December preview runs and shows what the closing would do.
      expect(previewBlockedReason(status, Period(2026, 12)), isNull);
    });

    test('the year: the reason of closing.year.close', () {
      expect(yearCloseBlockedReason(status), year);
    });

    test('the current month is closed with the server\'s warning', () {
      expect(
        notEndedNotice(status, Period(2026, 11)),
        startsWith('Листопад 2026 ще не закінчився'),
      );
      expect(notEndedNotice(status, Period(2026, 12)), isNull);
    });

    test('an older server without availableActions: nothing is blocked '
        'here, the server refuses on the call', () {
      final old = ClosingYearStatus(
        year: 2026,
        months: [ClosingMonth(period: Period(2026, 12))],
      );
      expect(closeBlockedReason(old, Period(2026, 12)), isNull);
      expect(yearCloseBlockedReason(old), isNull);
    });
  });
}
