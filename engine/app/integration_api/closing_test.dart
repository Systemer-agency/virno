// Month and year closing of the demo year through ClosingApi.
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/api/job_runner.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/closing/closing_api.dart';
import 'package:oblik/features/closing/closing_impact.dart';
import 'package:oblik/features/closing/closing_plan.dart';

import 'support/key_audit.dart';
import 'support/live_server.dart';

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('closing', () {
    late ClosingApi api;
    late String org;
    late int year;

    setUpAll(() async {
      api = ClosingApi(server!.rpc);
      org = await server.orgId();
      year = await server.demoYear();
    });

    test('the demo year is closed month by month', () async {
      final status = await api.status(org, year);
      expect(status.months, hasLength(12));
      expect(status.counts.closed, 12);
      expect(status.counts.accounting, 12);
      expect(status.lastClosed!.period, Period(year, 12));
      final steps = await api.steps();
      final codes = {for (final s in steps) s.code};
      for (final m in status.months) {
        expect(m.status, ClosingMonthStatus.closed, reason: m.period.label);
        expect(m.lockDate, '$year-12-31');
        // The list of the year has the counts of the steps, not the steps.
        expect(m.steps, isEmpty);
        expect(m.summary.steps, greaterThan(0), reason: m.period.label);
        expect(m.summary.failed, 0, reason: m.period.label);
      }
      for (final p in [Period(year, 1), Period(year, 3), Period(year, 12)]) {
        final m = await api.month(org, p);
        expect(m.status, ClosingMonthStatus.closed, reason: p.label);
        expect(m.steps, hasLength(status.month(p).summary.steps));
        for (final s in m.steps) {
          expect(codes, contains(s.code));
          expect(
            s.status,
            isNot(ClosingStepStatus.error),
            reason: '$p: ${s.code}',
          );
          // A step that does not apply to the organization is not run: it has
          // no time of a run, only its reason.
          if (s.notApplicable == null) {
            expect(s.ranAt, isNotNull, reason: '$p: ${s.code}');
          }
        }
      }
      // February: depreciation of the demo assets was accrued (the assets of a
      // demo year are commissioned in January at the latest, depreciation
      // starts the month after, П(С)БО 7 п. 29).
      final feb = await api.month(org, Period(year, 2));
      final dep = feb.steps.firstWhere((s) => s.code == 'assets.depreciation');
      expect(dep.status, ClosingStepStatus.done);
      expect(dep.diagnostics.first.severity, DiagnosticSeverity.info);
      expect(dep.diagnostics.first.message, contains('амортизацію'));
    });

    // The client reads every key of `closing.impact.start`; a closed month
    // without changes reports that nothing changes.
    test('the impact of re-closing a closed month is read in full', () async {
      final november = Period(year, 11);
      final audit = KeyAudit();
      // A long operation: the start answers with the task, the job with the
      // report.
      final raw = asJsonMap(
        await runJob(server!.rpc, 'closing.impact.start', {
          'org': org,
          'from': november.toString(),
        }),
      );
      final report = ClosingImpact.fromJson(audit.wrapMap(raw, 'impact'));
      expect(report.from, november);
      final m = report.month(november)!;
      expect(m.failed, isFalse);
      expect(m.unchanged, isTrue, reason: 'демо-рік закрито без змін');
      for (final t in m.trialBalance) {
        expect(t.account, isNotEmpty);
      }
      expect(
        audit.unread(),
        isEmpty,
        reason:
            'ключі відповіді closing.impact.start, яких не читає модель '
            'клієнта (features/closing/closing_impact.dart)',
      );
    });

    // The server marks the steps that do not apply to the organization (the
    // demo trading ТОВ has no production and no shops).
    test('the steps that do not apply are marked by the server', () async {
      final m = await api.month(org, Period(year, 1));
      final marked = [
        for (final s in m.steps)
          if (s.notApplicable != null) s,
      ];
      expect(marked, isNotEmpty);
      for (final s in marked) {
        expect(s.status, isNot(ClosingStepStatus.done), reason: s.code);
        expect(s.diagnostics, isEmpty, reason: s.code);
      }
    });

    test('preview → reopen → close December again', () async {
      final december = Period(year, 12);
      final preview = await api.preview(org, december);
      expect(
        preview.closed,
        isNull,
        reason: 'попередній перегляд нічого не закриває',
      );
      expect(preview.steps, isNotEmpty);
      expect(preview.hasErrors, isFalse);

      // The server's plan reopens December alone, then closes it.
      final reopen = await api.plan(
        org,
        december,
        goal: ClosingPlanGoal.reopen,
      );
      expect(reopen.feasible, isTrue);
      expect(reopen.opening!.reopens, [december]);
      final reopened = await api.planStep(
        org,
        december,
        code: reopen.code,
        goal: ClosingPlanGoal.reopen,
      );
      expect(reopened.reopened, [december]);
      final open = await api.status(org, year);
      expect(open.month(december).status, ClosingMonthStatus.open);
      expect(open.month(Period(year, 11)).status, ClosingMonthStatus.closed);
      expect(await server!.lockDate(), '$year-11-30');
      final plan = await api.plan(org, december);
      expect(plan.feasible, isTrue);
      expect(plan.label, 'Закрити місяць');
      expect(plan.closes, [december]);

      final run = await runPlan(
        plan,
        runStep: (code) => api.planStep(org, december, code: code),
      );
      expect(run, hasLength(1));
      expect(run.single.next, isNull);
      final closed = run.single.month!;
      expect(closed.closed, isTrue);
      expect(closed.error, isNull);
      expect(closed.hasErrors, isFalse);
      expect(
        closed.movements,
        greaterThan(0),
        reason: 'закриття 79 і доходів/витрат',
      );
      expect(await server.lockDate(), '$year-12-31');
      final again = await api.status(org, year);
      expect(again.month(december).status, ClosingMonthStatus.closed);
      expect(again.counts.open, 0);
    });

    test(
      'months close in order; the year closing reports its checks',
      () async {
        // For March of the next year, the plan closes January and February
        // first, or says why it cannot now.
        final march = await api.plan(org, Period(year + 1, 3));
        if (march.feasible) {
          expect(march.closes.first, Period(year + 1, 1));
        } else {
          expect(march.blocked, isNotEmpty);
        }
        final result = await api.closeYear(org, year);
        expect(result.closed, isTrue);
        expect(result.checks, isNotEmpty);
        for (final c in result.checks) {
          expect(c.message, isNotEmpty);
        }
        expect(
          result.checks.where((c) => c.severity == DiagnosticSeverity.error),
          isEmpty,
        );
      },
    );
  }, skip: skip);
}
