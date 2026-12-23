import '../../core/api/job_runner.dart';

import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/format/formatters.dart';
import '../../core/format/plural.dart';
import '../../core/format/period.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';
import 'closing_impact.dart';
import 'closing_models.dart';
import 'closing_plan.dart';
import '../../core/session_epoch.dart';

/// Typed calls of the `closing.*` methods.
class ClosingApi {
  const ClosingApi(this.rpc);

  final Rpc rpc;

  Future<JsonMap> _map(String method, JsonMap params) async =>
      asJsonMap(await rpc.call(method, params), method);

  Future<ClosingYearStatus> status(String org, int year) async =>
      ClosingYearStatus.fromJson(
        year,
        await _map('closing.month.list', {'org': org, 'year': year}),
      );

  /// [period] with its steps: outcomes, entries and diagnostics.
  Future<ClosingMonth> month(String org, Period period) async =>
      ClosingMonth.fromJson(
        await _map('closing.month.get', {
          'org': org,
          'period': period.toString(),
        }),
      );

  /// Dry run: what closing [period] would do, without saving anything.
  Future<ClosingRunResult> preview(String org, Period period) async =>
      ClosingRunResult.fromJson(
        await _map('closing.month.preview', {
          'org': org,
          'period': period.toString(),
        }),
      );

  /// The server's plan for closing (or reopening) [period]
  /// (`closing.plan.get`): the steps, whether they can run, and the command
  /// that names them.
  Future<ClosingPlan> plan(
    String org,
    Period period, {
    ClosingPlanGoal goal = ClosingPlanGoal.close,
  }) async => ClosingPlan.fromJson(
    await _map('closing.plan.get', {
      'org': org,
      'period': period.toString(),
      'goal': goal.wire,
    }),
  );

  /// Runs the next step with code [code] in the plan of [period]
  /// (`closing.plan.step`): one opening or one closing. With [lock], closings
  /// set the date of the prohibition of changes; [reason] is the reason for an
  /// opening (required in a year with filed statements: without it the server
  /// answers 1001 for the field `reason`).
  Future<PlanStepReport> planStep(
    String org,
    Period period, {
    required String code,
    ClosingPlanGoal goal = ClosingPlanGoal.close,
    bool lock = true,
    String? reason,
  }) async {
    final report = PlanStepReport.fromJson(
      await _map('closing.plan.step', {
        'org': org,
        'period': period.toString(),
        'code': code,
        'goal': goal.wire,
        'lock': lock,
        if (reason != null && reason.isNotEmpty) 'reason': reason,
      }),
    );
    // The step answers the month it closed only: its steps are read after it,
    // as the screen of the month reads them.
    final closed = report.month;
    if (closed == null) return report;
    return report.withMonth(
      closed.withMonth(await month(org, report.step.period)),
    );
  }

  /// What re-closing the closed months would change (`closing.impact.start`, a
  /// dry run): from [from], or from the first month that needs a re-closing, to
  /// the last closed month, at most [months] of them (`0` means only the first
  /// month that needs a re-closing, without the dry run). [progress] is a new
  /// UUID, with which [impactProgress] reports the step of the month being
  /// re-closed meanwhile. A long operation of the server in parts (one month
  /// per part, [runJob]): [control] shows the month and cancels the operation.
  Future<ClosingImpact> impact(
    String org, {
    Period? from,
    int? months,
    String? progress,
    JobControl? control,
  }) async => ClosingImpact.fromJson(
    asJsonMap(
      await runJob(rpc, 'closing.impact.start', {
        'org': org,
        if (from != null) 'from': from.toString(),
        'months': ?months,
        'progress': ?progress,
      }, control: control),
      'closing.impact.start',
    ),
  );

  /// The current position of the [impact] dry run with the same [progress]
  /// (`closing.impactProgress.get`); `null` if it has not started yet or has
  /// ended.
  Future<ImpactProgress?> impactProgress(String progress) async {
    final r = await _map('closing.impactProgress.get', {'progress': progress});
    final p = r['progress'];
    return p is Map ? ImpactProgress.fromJson(asJsonMap(p, 'progress')) : null;
  }

  /// The documents of [period] that would give different entries after a repost
  /// (`integrity.repost.start`, a dry run: nothing is saved), because after a
  /// program update the rules for a posted document may have changed. A long
  /// operation of the server in parts (one month per part): [control] shows
  /// where it is and cancels it ([runJob]).
  Future<RepostCheck> repostCheck(
    String org,
    Period period, {
    JobControl? control,
  }) async => RepostCheck.fromJson(
    asJsonMap(
      await runJob(rpc, 'integrity.repost.start', {
        'org': org,
        'from': period.fromIso,
        'to': period.toIso,
      }, control: control),
      'integrity.repost.start',
    ),
  );

  /// Progress of a year closing on the server (`job.list`: closing a year is a
  /// long operation, one month per step): `(done, total)` of the running one,
  /// or `null` if none is running.
  Future<(int, int?)?> yearProgress() async {
    final list = await rpc.call('job.list', const <String, Object?>{});
    if (list is! List) return null;
    for (final item in list) {
      if (item is! Map) continue;
      final job = JsonReader(item.cast<String, Object?>());
      if (job.optString('method') == 'closing.year.close' &&
          JobState.parse(job.optString('state')) == JobState.running) {
        return (job.optInt('done') ?? 0, job.optInt('total'));
      }
    }
    return null;
  }

  /// Closes [year] (`closing.year.close`): the months it closed and the
  /// year-end checks; the steps of its last month (December when it closed
  /// none) are read after it.
  Future<ClosingRunResult> closeYear(String org, int year) async {
    final json = await _map('closing.year.close', {'org': org, 'year': year});
    final months = JsonReader(json).mapList('months');
    final last = months.isEmpty
        ? null
        : Period.tryParse(JsonReader(months.last).optString('period') ?? '');
    final result = ClosingRunResult.fromJson({
      ...json,
      if (months.isNotEmpty) 'notices': months.last['notices'],
    });
    return result.withMonth(await month(org, last ?? Period(year, 12)));
  }
}

final closingApiProvider = Provider<ClosingApi>(
  (ref) => ClosingApi(ref.watch(rpcProvider)),
);

/// Registered closing steps in execution order (`closingSteps` of the build
/// model).
final closingStepsMetaProvider =
    FutureProvider.autoDispose<List<ClosingStepDef>>((ref) async {
      final model = await metaModelOf(ref);
      return [
        for (final s in model.elements('closingSteps'))
          ClosingStepDef.fromJson(s),
      ]..sort((a, b) => a.order.compareTo(b.order));
    });

/// Steps by code (labels for run results). Empty while loading or when the
/// server does not provide `meta.closingSteps`.
final closingStepsByCodeProvider = Provider<Map<String, ClosingStepDef>>((ref) {
  final steps = ref.watch(closingStepsMetaProvider).value ?? const [];
  return {for (final s in steps) s.code: s};
});

/// Key of [closingStatusProvider].
typedef ClosingKey = ({String org, int year});

/// The closing state follows every change that may alter the books
/// ([ChangeNotification.mayChangeBooks]): a document, a closing, a period lock
/// and the closing inputs that are not documents (a rate entered for a date in
/// a closed month makes it «Потребує перезакриття»).
bool closingFollows(ChangeNotification c) => c.mayChangeBooks;

/// `closing.month.list` of an organization for a year. Shared by «Закриття» and
/// «Головна», and invalidated after every closing action. Kept for the session,
/// it reads the year again on every change of the database that may make a
/// month stale ([closingFollows]), whether or not the page is shown.
final closingStatusProvider = FutureProvider.autoDispose
    .family<ClosingYearStatus, ClosingKey>((ref, key) {
      keepForSession(ref);
      reloadOnChanges(ref, closingFollows);
      return ref.watch(closingApiProvider).status(key.org, key.year);
    });

/// Key of [closingMonthProvider].
typedef ClosingMonthKey = ({String org, Period period});

/// `closing.month.get`: the selected month of «Закриття» with its steps. It
/// follows [closingStatusProvider] of its year, so every closing action that
/// invalidates the status reloads the steps too.
final closingMonthProvider = FutureProvider.autoDispose
    .family<ClosingMonth, ClosingMonthKey>((ref, key) async {
      keepForSession(ref);
      await ref.watch(
        closingStatusProvider((org: key.org, year: key.period.year)).future,
      );
      return ref.watch(closingApiProvider).month(key.org, key.period);
    });

/// Key of [closingImpactProvider]: the month to start from (`null` means the
/// first month that needs a re-closing).
typedef ClosingImpactKey = ({String org, Period? from});

/// `closing.impact.start` without `from` and with `months: 0`: finds the first
/// closed month that needs a re-closing, without the dry run. «Вплив виправлень
/// минулих періодів» opens that month and computes its impact when the
/// accountant asks.
final closingRecloseSeekProvider = FutureProvider.autoDispose
    .family<ClosingImpact, String>((ref, org) {
      reloadOnChanges(ref, closingFollows);
      return ref.watch(closingApiProvider).impact(org, months: 0);
    });

/// The state of «Що зміниться після перезакриття» of a month: not computed
/// yet, the dry run going ([progress]), its [report] or its [error].
class ImpactRun {
  const ImpactRun({
    this.running = false,
    this.progress,
    this.report,
    this.error,
  });

  final bool running;

  /// Where the dry run is now (`null` if not known yet).
  final ImpactProgress? progress;
  final ClosingImpact? report;
  final Object? error;
}

/// `closing.impact.start` for one month, computed when the accountant presses
/// «Порахувати» ([ClosingImpactRunner.run]: the dry run of a month on a full
/// database takes up to a minute and holds the database, so the tab does not
/// start it by itself). While it runs, the progress is read every
/// [ClosingImpactRunner.pollEvery] (`closing.impactProgress.get`). The result
/// is kept for the session while the status of the month's year stays the same:
/// a changed document or a closing discards it. The screen and the re-closing
/// dialog share it. It covers one month (`months: 1`) because a dry run of
/// every later closed month on a full database takes 8–15 minutes.
final closingImpactProvider = NotifierProvider.autoDispose
    .family<ClosingImpactRunner, ImpactRun, ClosingImpactKey>(
      ClosingImpactRunner.new,
    );

class ClosingImpactRunner extends Notifier<ImpactRun> {
  ClosingImpactRunner(this._key);

  final ClosingImpactKey _key;

  /// How often the progress is polled while the dry run is running.
  static const pollEvery = Duration(milliseconds: 700);

  /// A new [build] (the status changed) forgets a run still going.
  int _generation = 0;

  @override
  ImpactRun build() {
    keepForSession(ref);
    final from = _key.from;
    if (from != null) {
      ref.watch(closingStatusProvider((org: _key.org, year: from.year)));
    } else {
      reloadOnChanges(ref, closingFollows);
    }
    _generation++;
    return const ImpactRun();
  }

  /// Computes the impact (the dry run on the server) unless it is going.
  Future<void> run() async {
    if (state.running) return;
    final generation = _generation;
    bool current() => ref.mounted && generation == _generation;
    final api = ref.read(closingApiProvider);
    final token = newRequestId();
    state = const ImpactRun(running: true);
    Timer? next;
    var done = false;
    void poll() {
      next = Timer(pollEvery, () async {
        if (done || !current()) return;
        try {
          final p = await api.impactProgress(token);
          if (!done && current() && p != null) {
            state = ImpactRun(running: true, progress: p);
          }
        } on Object {
          // The progress is a hint: the answer of the run decides.
        }
        if (!done && current()) poll();
      });
    }

    poll();
    try {
      final report = await api.impact(
        _key.org,
        from: _key.from,
        months: 1,
        progress: token,
      );
      if (current()) state = ImpactRun(report: report);
    } on Object catch (e) {
      if (current()) state = ImpactRun(error: e);
    } finally {
      done = true;
      next?.cancel();
    }
  }
}

/// Text for a month before the start of accounting, or `null`.
String? beforeStartReason(ClosingYearStatus status, Period target) {
  if (target.year != status.year) return null;
  if (!status.month(target).status.isBeforeStart) return null;
  final start = status.accountingStart;
  return '${target.label} — до початку обліку'
      '${start == null || start.isEmpty ? '' : ' (${Fmt.date(start)})'}: '
      'закривати його не потрібно';
}

/// Why [target] cannot be closed now: the server's reason in the month's
/// `availableActions.close`, the same text `closing.month.close` itself returns
/// (a month that has not begun, one before later closed months, one before the
/// start of accounting). `null` if it can be closed, or if the server did not
/// say (an older server rejects the call anyway).
String? closeBlockedReason(ClosingYearStatus status, Period target) {
  if (target.year != status.year) return null;
  return _blocked(status.month(target).actions, 'close');
}

/// Why the year cannot be closed now: `availableActions.closeYear` of
/// `closing.month.list` (December has not begun…), or `null`.
String? yearCloseBlockedReason(ClosingYearStatus status) =>
    _blocked(status.actions, 'closeYear');

String? _blocked(AvailableActions actions, String id) {
  final a = actions[id];
  if (a == null || a.enabled) return null;
  return a.reason ?? 'Зараз недоступно';
}

/// The server's warning of closing [target] before its end
/// (`closeNotice` of the month), or `null` once it has ended.
String? notEndedNotice(ClosingYearStatus status, Period target) =>
    target.year == status.year ? status.month(target).closeNotice : null;

/// Why the closing of [target] cannot be previewed now, or `null`: the server's
/// reason in `availableActions.preview` (the rejection of
/// `closing.month.preview`).
String? previewBlockedReason(ClosingYearStatus status, Period target) {
  if (target.year != status.year) return null;
  return _blocked(status.month(target).actions, 'preview');
}

/// Why [target] cannot be reopened now (`availableActions.reopen`), or
/// `null`.
String? reopenBlockedReason(ClosingYearStatus status, Period target) {
  if (target.year != status.year) return null;
  return _blocked(status.month(target).actions, 'reopen');
}

/// Whether every month of the year has been closed (the year closing has
/// nothing left to close).
/// Months before the start of accounting do not count.
bool yearClosed(ClosingYearStatus status) =>
    status.counts.accounting > 0 && status.counts.open == 0;

/// Whether the whole year precedes the start of accounting, so there is nothing
/// to close.
bool yearBeforeStart(ClosingYearStatus status) =>
    status.counts.accounting == 0 && status.counts.beforeStart > 0;

/// «Закрито 2 з 2 місяців», from the server's counts (`counts`), leaving out
/// the months before the start of accounting. The months that «потребує
/// перезакриття» are mentioned too («Закрито 0 з 12 місяців · потребує
/// перезакриття 12»): they have closings, just stale ones, and «0 з 12» alone
/// would read as nothing closed.
String closedCountText(ClosingYearStatus status) {
  final c = status.counts;
  return 'Закрито ${c.closed} з '
      '${counted(c.accounting, 'місяця', 'місяців', 'місяців')}'
      '${c.needsReclose > 0 ? ' · потребує перезакриття ${c.needsReclose}' : ''}';
}

/// «облік з 01.10.2026» when the year has months before the start of
/// accounting, or `null`.
String? accountingStartNote(ClosingYearStatus status) {
  final start = status.accountingStart;
  if (start == null || start.isEmpty || status.counts.beforeStart == 0) {
    return null;
  }
  return 'облік з ${Fmt.date(start)}';
}

/// Comma separated month names: `Січень, Лютий 2026` style lists are too
/// long in dialogs, so the year is omitted when all periods share it.
String periodList(List<Period> periods) {
  if (periods.isEmpty) return '';
  final sameYear = periods.every((p) => p.year == periods.first.year);
  if (!sameYear) return periods.map((p) => p.label).join(', ');
  final names = periods.map((p) => Period.monthNames[p.month - 1]).join(', ');
  return '$names ${periods.first.year}';
}
