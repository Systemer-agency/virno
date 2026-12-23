import '../../core/format/period.dart';
import '../../core/json.dart';
import 'closing_models.dart';
import '../../core/models/server_enums.g.dart';

// The enums for a plan's purpose (`goal`) and its step kind are generated.
export '../../core/models/server_enums.g.dart'
    show ClosingPlanGoal, ClosingPlanStepKind;

/// Adapter for the server's plan: `closing.plan.get` describes, step by step,
/// what closing (or reopening) a month does, and `closing.plan.step` runs its
/// next step. The screen shows the plan verbatim and runs only that plan. It
/// has no separate ordering rules: a month list kept by the screen could
/// promise «Закрити 12 місяців», which the server would then reject.

/// The kind of a step of a plan: [ClosingPlanStepKind.parse] with the
/// fallback of the client, an unknown kind is [ClosingPlanStepKind.close].
ClosingPlanStepKind closingPlanStepKindOf(String? wire) =>
    ClosingPlanStepKind.parse(wire) ?? ClosingPlanStepKind.close;

/// A plan step, as worded by the server.
class ClosingPlanStep {
  const ClosingPlanStep({
    required this.kind,
    required this.period,
    required this.label,
    this.reopens = const [],
    this.blocked,
    this.reasonNeeded,
  });

  factory ClosingPlanStep.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ClosingPlanStep(
      kind: closingPlanStepKindOf(r.optString('kind')),
      period: Period.tryParse(r.stringOr('period', '')) ?? Period(2000, 1),
      label: r.stringOr('label', ''),
      reopens: [for (final p in r.stringList('reopens')) ?Period.tryParse(p)],
      blocked: r.optString('blocked'),
      reasonNeeded: r.optString('reasonNeeded'),
    );
  }

  final ClosingPlanStepKind kind;
  final Period period;

  /// «Відкрити лютий 2026 — скасувати закриття лютого–листопада 2026».
  final String label;

  /// An opening: the months it reopens.
  final List<Period> reopens;

  /// Why the step cannot run.
  final String? blocked;

  /// Why opening a year with filed statements needs a reason.
  final String? reasonNeeded;
}

/// How far a stopped run of the plan got.
class PlanProgress {
  const PlanProgress({
    required this.label,
    required this.done,
    required this.total,
    this.stopped,
  });

  factory PlanProgress.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return PlanProgress(
      label: r.stringOr('label', ''),
      done: r.intOr('done', 0),
      total: r.intOr('total', 0),
      stopped: r.optString('stopped'),
    );
  }

  final String label;
  final int done;
  final int total;
  final String? stopped;
}

/// `closing.plan.get`.
class ClosingPlan {
  const ClosingPlan({
    required this.period,
    required this.goal,
    required this.steps,
    required this.feasible,
    required this.label,
    required this.code,
    this.text = '',
    this.blocked,
    this.progress,
  });

  factory ClosingPlan.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final progress = json['progress'];
    return ClosingPlan(
      period: Period.tryParse(r.stringOr('period', '')) ?? Period(2000, 1),
      goal: ClosingPlanGoal.parse(json['goal']) ?? ClosingPlanGoal.close,
      steps: [for (final s in r.mapList('steps')) ClosingPlanStep.fromJson(s)],
      feasible: json['feasible'] == true,
      label: r.stringOr('label', ''),
      text: r.stringOr('text', ''),
      code: r.stringOr('code', ''),
      blocked: r.optString('blocked'),
      progress: progress is Map
          ? PlanProgress.fromJson(asJsonMap(progress, 'progress'))
          : null,
    );
  }

  final Period period;
  final ClosingPlanGoal goal;
  final List<ClosingPlanStep> steps;

  /// Every step can run.
  final bool feasible;

  /// «Відкрити лютий, перезакрити січень і закрити 11 місяців».
  final String label;

  /// What the plan does, for the confirmation.
  final String text;

  /// The plan for `closing.plan.step`.
  final String code;

  /// Why the plan cannot run (or has nothing to do).
  final String? blocked;
  final PlanProgress? progress;

  /// The months the plan closes (or re-closes), in order.
  List<Period> get closes => [
    for (final s in steps)
      if (s.kind != ClosingPlanStepKind.open) s.period,
  ];

  /// The opening step, if the plan has one.
  ClosingPlanStep? get opening =>
      steps.where((s) => s.kind == ClosingPlanStepKind.open).firstOrNull;

  /// Why an opening of the plan needs a reason, if it does.
  String? get reasonNeeded => opening?.reasonNeeded;
}

/// What one `closing.plan.step` did.
class PlanStepReport {
  const PlanStepReport({
    required this.step,
    required this.done,
    required this.total,
    this.month,
    this.reopened = const [],
    this.next,
    this.code,
  });

  factory PlanStepReport.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final month = json['month'];
    final reopened = json['reopened'];
    final next = json['next'];
    return PlanStepReport(
      step: ClosingPlanStep.fromJson(asJsonMap(json['step'] ?? {}, 'step')),
      done: r.intOr('done', 0),
      total: r.intOr('total', 0),
      month: month is Map
          ? ClosingRunResult.fromJson(asJsonMap(month, 'month'))
          : null,
      reopened: reopened is Map ? _periods(reopened) : const [],
      next: next is Map
          ? ClosingPlanStep.fromJson(asJsonMap(next, 'next'))
          : null,
      code: r.optString('code'),
    );
  }

  static List<Period> _periods(Map<Object?, Object?> report) => [
    for (final p in JsonReader(
      asJsonMap(report, 'reopened'),
    ).stringList('reopened'))
      ?Period.tryParse(p),
  ]..sort();

  final ClosingPlanStep step;
  final int done;
  final int total;

  /// The result of a closing (or re-closing) step; `closed: false` means it
  /// failed.
  final ClosingRunResult? month;

  /// An opening: the months reopened.
  final List<Period> reopened;

  /// If the plan continues: its next step and the plan code for it.
  final ClosingPlanStep? next;
  final String? code;

  /// The step's closing failed, so the plan stopped there.
  bool get failed => month?.notClosed ?? false;

  /// The report with [month] for its closing (its steps read after it).
  PlanStepReport withMonth(ClosingRunResult month) => PlanStepReport(
    step: step,
    done: done,
    total: total,
    month: month,
    reopened: reopened,
    next: next,
    code: code,
  );
}

/// Runs [plan] on the server, one step per call ([runStep] is one
/// `closing.plan.step` with the plan code), as long as the server returns a
/// next step. [stop] is checked before every step; stopping leaves the closed
/// months closed. [onStep] is called for every completed step. Returns the
/// completed steps in order; the last one may have failed
/// ([PlanStepReport.failed]).
Future<List<PlanStepReport>> runPlan(
  ClosingPlan plan, {
  required Future<PlanStepReport> Function(String code) runStep,
  bool Function()? stop,
  void Function(PlanStepReport report)? onStep,
}) async {
  final done = <PlanStepReport>[];
  String? code = plan.code;
  // Never runs more steps than the confirmed plan had: the remainder the server
  // returns is that plan rebuilt, never longer.
  while (code != null &&
      done.length < plan.steps.length &&
      !(stop?.call() ?? false)) {
    final report = await runStep(code);
    done.add(report);
    onStep?.call(report);
    if (report.failed || report.next == null) break;
    code = report.code;
  }
  return done;
}
