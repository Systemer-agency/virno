import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/models/org_profile.dart';
import '../../../core/models/sections.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/providers.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_target/action_target.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/actions/push_page.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../../../core/ui/form_grid/form_grid.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/split_pane/split_pane.dart';
import '../../../shell/routes.dart';
import '../../print/print_actions.dart';
import '../../regforms/regforms_api.dart';
import '../../sections/section_slots.dart';
import '../../sections/sections_provider.dart';
import '../closing_api.dart';
import '../closing_plan.dart';
import '../closing_impact_panel/closing_impact_panel.dart';
import '../closing_impact_view/closing_impact_view.dart';
import 'closing_dialogs/closing_dialogs.dart';
import '../closing_models.dart';
import '../closing_month_grid.dart';
import '../closing_slots.dart';
import '../closing_steps_view.dart';
import '../diagnostic_view.dart';
import '../../../core/format/plural.dart';

/// Report parameters for [period] according to the report's declared
/// parameters (`from`/`to`, `date`, `period`, `year`).
JsonMap periodReportParams(ReportMeta meta, Period period) => {
  for (final p in meta.params)
    if (switch (p.name) {
          'from' => period.fromIso,
          'to' || 'date' => period.toIso,
          'period' => period.toString(),
          'year' => period.year,
          _ => null,
        }
        case final Object value)
      p.name: value,
};

/// Steps a month would run when it has no recorded steps yet: registered
/// steps whose scope applies to the month, all pending.
List<ClosingStepState> plannedSteps(List<ClosingStepDef> meta, Period p) => [
  for (final s in meta)
    if (switch (s.scope) {
      ClosingStepScope.everyMonth => true,
      ClosingStepScope.quarterEnd => p.month % 3 == 0,
      ClosingStepScope.yearEnd => p.month == 12,
    })
      ClosingStepState(code: s.code, label: s.label, processors: s.processors),
];

/// A processor the page offers as a button (`processors` of the year and of
/// a step): the page its module draws ([processorScreen]) or the generic
/// `ProcessorPage` of `meta.sections`.
final class _Processor {
  const _Processor({
    required this.id,
    required this.label,
    required this.icon,
    required this.open,
  });

  final String id;
  final String label;
  final IconData icon;

  /// Opens the processor: a processor of a step on its month [period]
  /// (which becomes the working period, `shell/month_of_address.dart`), a
  /// processor of the year without one.
  final Future<void> Function(Period? period) open;
}

/// «Закриття періоду»: month grid of a year, steps and diagnostics of the
/// selected month, preview / close / reopen month and close year.
///
/// Keys: ←/→ month, PgUp/PgDn year (on the month grid), Ctrl+Enter close
/// month, F9 preview, Ctrl+Shift+F5 refresh.
class ClosingPage extends ConsumerStatefulWidget {
  const ClosingPage({
    super.key,
    this.initialPeriod,
    this.initialYear,
    this.initialTab,
  });

  /// Month to select (`?period=YYYY-MM`).
  final Period? initialPeriod;

  /// Year to show (`?year=YYYY`) when no period is given.
  final int? initialYear;

  /// `impact` (`?tab=impact`, the processor «Вплив виправлень минулих
  /// періодів»): the page opens on «Що зміниться після перезакриття» of
  /// [initialPeriod], or of the first closed month that needs a re-closing.
  final String? initialTab;

  /// The [initialTab] value that opens the re-closing impact.
  static const impactTab = 'impact';

  /// Key of the page's single scroll on a phone.
  static const phoneScrollKey = Key('closing-phone-scroll');

  @override
  ConsumerState<ClosingPage> createState() => _ClosingPageState();
}

/// What the page shows while an action of [id] does its work.
const _busyLabels = {
  'preview': 'Попередній розрахунок…',
  'closeMonth': 'Закриття місяця…',
  'reopen': 'Відкриття місяця…',
  'closeYear': 'Закриття року…',
};

class _ClosingPageState extends ConsumerState<ClosingPage> {
  final _gridFocus = FocusNode(debugLabel: 'closing-months');

  /// Progress of the year closing on the server («6 з 13»), read while it runs
  /// (`job.list`); `null` if not known yet.
  final _yearProgress = ValueNotifier<(int, int?)?>(null);
  late Period _selected;
  int? _step;
  bool _showNotApplicable = false;

  /// «Що зміниться після перезакриття» is shown instead of the steps.
  late bool _impact = widget.initialTab == ClosingPage.impactTab;

  /// `?tab=impact` without a month: the page looks for the first closed
  /// month that needs a re-closing (`closing.impact.start` without `from`).
  late bool _seekImpact = _impact && widget.initialPeriod == null;

  /// The search found no closed month that needs a re-closing.
  bool _noneToReclose = false;

  /// The last preview of each month on this page: a step not run yet shows the
  /// diagnostics the preview found (instead of «Крок ще не виконувався» after
  /// the preview found four warnings). Dropped when the year is read again
  /// ([_refresh]: a closing, a reopening, Ctrl+Shift+F5).
  final _previewed = <Period, ClosingRunResult>{};

  int get _year => _selected.year;

  /// The session's providers, taken while the page exists: the status of a year
  /// is cached beyond the page (the dashboard shows it too), so what a closing
  /// changed is read again even if the page is gone while the server was
  /// closing.
  late final ProviderContainer _session;

  @override
  void initState() {
    super.initState();
    _session = ProviderScope.containerOf(context, listen: false);
    final working = ref.read(workingPeriodProvider);
    final year = widget.initialYear;
    _selected =
        widget.initialPeriod ??
        (year == null || year == working.year ? working : Period(year, 1));
  }

  @override
  void dispose() {
    _gridFocus.dispose();
    _yearProgress.dispose();
    super.dispose();
  }

  void _select(Period p) {
    if (p == _selected) return;
    setState(() {
      _selected = p;
      _step = null;
    });
  }

  /// Rereads the year, and with it the steps of the selected month
  /// ([closingMonthProvider] follows the year; on Ctrl+Shift+F5 and after every
  /// closing action). Completes once the year has arrived, so an action ends on
  /// the state it produced: after «Відкрити місяць» the button cannot be
  /// pressed again while the old «Закритий» is still shown. A failure stays on
  /// the page ([AsyncView] with «Повторити»).
  Future<void> _refresh(String org) async {
    final key = (org: org, year: _year);
    _previewed.clear();
    _session.invalidate(closingStatusProvider(key));
    // A page that is gone does not wait.
    if (!mounted) return;
    try {
      await ref.read(closingStatusProvider(key).future);
    } on Object {
      // shown by the page
    }
  }

  KeyEventResult _onGridKey(KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    if (HardwareKeyboard.instance.isControlPressed ||
        HardwareKeyboard.instance.isAltPressed) {
      return KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.arrowLeft) {
      _select(_selected.previous());
    } else if (key == LogicalKeyboardKey.arrowRight) {
      _select(_selected.next());
    } else if (key == LogicalKeyboardKey.pageUp) {
      _select(Period(_year - 1, _selected.month));
    } else if (key == LogicalKeyboardKey.pageDown) {
      _select(Period(_year + 1, _selected.month));
    } else if (key == LogicalKeyboardKey.home) {
      _select(Period(_year, 1));
    } else if (key == LogicalKeyboardKey.end) {
      _select(Period(_year, 12));
    } else {
      return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  Map<String, ClosingStepDef> get _meta => ref.read(closingStepsByCodeProvider);

  OrgProfile get _profile =>
      OrgProfile.of(ref.read(activeOrganizationProvider).value);

  /// What the modules add to the page (closingPage).
  ClosingExtensions get _extensions =>
      closingExtensionsOf(ref.read(activeModulesProvider));

  /// The year processors: those of the loaded [status], or, before it loads,
  /// those of `meta.closingSteps` (the same list).
  List<String> _yearProcessors(ClosingYearStatus? status) =>
      status?.processors ??
      yearProcessorsOf(ref.read(closingStepsMetaProvider).value ?? const []);

  /// Buttons for the processors [codes] of [org]: each opens its module's page
  /// (processorScreen) or, without one, the generic `ProcessorPage` for the
  /// processor in `meta.sections`; a processor the menu does not have either is
  /// left out. Both open over this page ([_openOver]).
  List<_Processor> _processors(String org, List<String> codes) {
    final modules = ref.read(activeModulesProvider);
    return [
      for (final code in codes)
        if (processorScreenOf(modules, code) case final screen?)
          _Processor(
            id: screen.button?.id ?? 'processor-$code',
            label: screen.button?.label ?? _processorLabel(code),
            icon: screen.button?.icon ?? Icons.play_circle_outline,
            // Opens the module's page for the month over this page, so «←»
            // returns to the same month and step.
            open: (period) => _openOver(org, screen.location(period: period)),
          )
        else if (_menuProcessor(code) case (final section, final item))
          _Processor(
            id: 'processor-$code',
            label: item.label,
            icon: Icons.play_circle_outline,
            open: (_) async {
              ref.read(lastSectionProvider.notifier).set(section);
              await _openOver(org, AppRoutes.processor(section, code));
            },
          ),
    ];
  }

  /// Opens a processor's page ([location]) over this one and, on return, reads
  /// the year again ([_refresh]): what was done there (an asset card changed
  /// from «Розрахунок за активами», the costing recalculated, a document
  /// reposted) may change the steps and the state of the months, and the page
  /// shows them without Ctrl+Shift+F5.
  Future<void> _openOver(String org, String location) async {
    await pushPage<void>(context, location);
    if (!mounted) return;
    await _refresh(org);
  }

  /// The processor [code] of `meta.sections` that the generic
  /// `ProcessorPage` runs (it has a method): its section and item.
  (String, SectionItem)? _menuProcessor(String code) {
    for (final s
        in ref.watch(sectionsProvider).value ?? const <SectionInfo>[]) {
      for (final i in s.items) {
        if (i.kind == MenuItemKind.processor &&
            i.code == code &&
            i.method != null) {
          return (s.code, i);
        }
      }
    }
    return null;
  }

  /// The name of the processor [code] in `meta.sections`, or the code.
  String _processorLabel(String code) {
    for (final s
        in ref.watch(sectionsProvider).value ?? const <SectionInfo>[]) {
      for (final i in s.items) {
        if (i.kind == MenuItemKind.processor && i.code == code) {
          return i.label;
        }
      }
    }
    return code;
  }

  // --- actions -------------------------------------------------------------

  Future<String?> _preview(String org, ClosingYearStatus status) async {
    final period = _selected;
    final result = await ref.read(closingApiProvider).preview(org, period);
    if (!mounted) return null;
    // Uses the same rule as the page's «Закрити місяць», the server's reason,
    // so a month blocked there is not offered for closing from its preview
    // either.
    final blocked = closeBlockedReason(status, period);
    final canClose = blocked == null;
    final proceed = await showClosingResultDialog(
      context,
      title: 'Попередній перегляд закриття: ${period.label}',
      note: 'Розрахунок виконано без збереження: рухи не записано.',
      sections: [
        RunSection(title: period.label, result: result, period: period),
      ],
      meta: _meta,
      proceedLabel: canClose ? 'Закрити місяць' : null,
      proceedBlocked: blocked,
    );
    if (mounted) setState(() => _previewed[period] = result);
    if (proceed && mounted) await _close(org, status);
    return null;
  }

  /// The document «Закриття місяця» of [period], or `null` if there is none.
  static String? _closingDocOf(ClosingYearStatus? status, Period period) {
    if (status == null) return null;
    for (final m in status.months) {
      if (m.period == period) return m.docId;
    }
    return null;
  }

  Future<String?> _printClosing(String docId) async {
    await openPrintForm(
      context,
      ref.read(pdfOpenerProvider),
      DocumentPrint(docId),
    );
    return null;
  }

  /// «Закрити місяць»: the server's plan (`closing.plan.get`) is shown word for
  /// word and then run one month per call, with progress and «Зупинити»
  /// (`closing.plan.step`). The screen keeps no separate list of months.
  Future<String?> _close(String org, ClosingYearStatus status) async {
    final target = _selected;
    if (closeBlockedReason(status, target) != null) return null;
    final api = ref.read(closingApiProvider);
    final plan = await api.plan(org, target);
    if (!mounted) return null;
    final reclose =
        status.month(target).status == ClosingMonthStatus.needsReclose;
    // Before a re-closing is confirmed, it can show what it would change
    // (`closing.impact.start`, a dry run on the server): the tab's report, or
    // «Порахувати» in the dialog. The closing need not wait for it.
    final lock = await showCloseMonthDialog(
      context,
      target: target,
      plan: plan,
      reclose: reclose,
      notEnded: notEndedNotice(status, target),
      org: reclose ? org : null,
    );
    if (lock == null || !mounted) return null;
    // For an opening in a year with filed statements, the reason is asked
    // first.
    String? reason;
    if (plan.reasonNeeded case final why?) {
      reason = await _askReason(why);
      if (reason == null || !mounted) return null;
    }
    // The page runs the plan, the dialog shows it: the status of the year is
    // read again when the run really ends, even if the page went meanwhile.
    final progress = PlanRunProgress(plan);
    final reports = <PlanStepReport>[];
    Object? error;
    final running = () async {
      try {
        await runPlan(
          plan,
          runStep: (code) =>
              api.planStep(org, target, code: code, lock: lock, reason: reason),
          stop: () => progress.stop,
          onStep: (r) {
            reports.add(r);
            progress.stepped(r);
          },
        );
      } on Object catch (e) {
        error = e;
      }
    }();
    final shown = showPlanRunDialog(
      context,
      progress: progress,
      until: running,
    );
    try {
      await running;
    } finally {
      await _refresh(org);
    }
    // The result after the dialog of the run is gone.
    await shown;
    final last = reports.lastOrNull;
    final run = PlanRun(
      reports: reports,
      error: error,
      stopped:
          progress.stop &&
          error == null &&
          (last == null || (!last.failed && last.next != null)),
    );
    if (!mounted) return null;
    final sections = [
      for (final r in run.reports)
        if (r.month case final month?)
          RunSection(
            title: r.step.period.label,
            result: month,
            period: r.step.period,
          ),
    ];
    final opened = [for (final r in run.reports) ...r.reopened];
    final failed = run.reports.lastOrNull?.failed ?? false;
    final failedAt = failed ? run.reports.last.step.period : null;
    final notes = <String>[
      if (opened.isNotEmpty) 'Відкрито: ${periodList(opened)}.',
      // The server's headline (the step, its first error and the advice) heads
      // the month's section, so the note adds only where a run of several
      // months stopped (otherwise the advice would appear twice).
      if (failedAt != null && failedAt != target)
        'Закриття зупинено на місяці «${failedAt.label}»: наступні місяці '
            'не закривались.',
      if (failedAt == target && (run.reports.last.month?.error ?? '').isEmpty)
        'Усуньте помилки і повторіть закриття.',
      if (run.stopped)
        'План зупинено: виконано ${run.reports.lastOrNull?.done ?? 0} з '
            '${plan.steps.length} кроків. Закриті місяці лишились закритими; '
            '«Закрити місяць» на ${target.label} продовжить план.',
    ];
    final title = !run.complete
        ? (run.stopped ? 'План зупинено' : 'Закриття не завершено')
        : sections.length > 1
        ? 'Закрито ${counted(sections.length, 'місяць', 'місяці', 'місяців')}'
        : 'Місяць закрито: ${target.label}';
    if (run.complete && sections.isNotEmpty) {
      showInfoSnack(context, title);
    }
    await showClosingResultDialog(
      context,
      title: title,
      sections: sections,
      meta: _meta,
      error: run.error,
      note: notes.isEmpty ? null : notes.join(' '),
    );
    return null;
  }

  /// Asks for the reason of an opening in a year with filed statements; [why]
  /// is the server's explanation. Returns `null` if the accountant cancels.
  Future<String?> _askReason(String why) => showAppDialog<String>(
    context,
    builder: (_) => FormDialog<String>(
      id: 'reopen-reason',
      title: 'Відкрити місяць року з поданою звітністю',
      saveLabel: 'Відкрити',
      message: why,
      fields: const [
        FieldMeta(
          name: 'reason',
          label: 'Причина відкриття (запише журнал)',
          kind: FieldKind.string,
          required: true,
        ),
      ],
      save: (values) async => '${values['reason'] ?? ''}'.trim(),
    ),
  );

  /// «Відкрити місяць»: the server's reopening plan (the months it reopens) is
  /// confirmed and then run (`closing.plan.step`).
  Future<String?> _reopen(String org, ClosingYearStatus status) async {
    final target = _selected;
    if (reopenBlockedReason(status, target) != null) return null;
    final api = ref.read(closingApiProvider);
    final plan = await api.plan(org, target, goal: ClosingPlanGoal.reopen);
    if (!mounted || !plan.feasible) return null;
    final months = plan.opening?.reopens ?? [target];
    final filed = await _filedReports(org, months);
    if (!mounted) return null;
    // Gets the month's steps that wrote entries, as the server names them: the
    // next closing runs them again.
    final steps = await ref.read(
      closingMonthProvider((org: org, period: target)).future,
    );
    if (!mounted) return null;
    if (!await showReopenDialog(
      context,
      target: target,
      months: months,
      filed: filed,
      today: ref.read(businessTodayProvider),
      redone: [
        for (final s in steps.steps)
          if (s.status == ClosingStepStatus.done &&
              ((s.movements ?? 0) > 0 || s.entries.isNotEmpty))
            s.displayLabel(_meta),
      ],
    )) {
      return null;
    }
    if (!mounted) return null;
    try {
      String? reason;
      if (plan.reasonNeeded case final why?) {
        reason = await _askReason(why);
        if (reason == null || !mounted) return null;
      }
      final report = await api.planStep(
        org,
        target,
        code: plan.code,
        goal: ClosingPlanGoal.reopen,
        reason: reason,
      );
      final reopened = report.reopened;
      return reopened.isEmpty
          ? 'Місяць відкрито: ${target.label}'
          : 'Відкрито: ${periodList(reopened)}';
    } finally {
      await _refresh(org);
    }
  }

  /// The reports exported for [months] (from the journal of submissions), one
  /// line per report, newest first. A failure of the journal does not stop the
  /// reopening; only the reminder is left out.
  Future<List<FiledReport>> _filedReports(
    String org,
    List<Period> months,
  ) async {
    final api = ref.read(regformsApiProvider);
    final lines = <String>[];
    final reports = <FiledReport>[];
    try {
      for (final year in {for (final m in months) m.year}) {
        for (final s in await api.submissions(
          org: org,
          year: year,
          mainOnly: true,
        )) {
          if (!months.any((m) => reportPeriodCovers(s.period, m))) continue;
          final line =
              '${s.title.isEmpty ? s.form : s.title} за ${s.periodLabel}'
              '${s.fileName.isEmpty ? '' : ' (${s.fileName})'}';
          if (!lines.contains(line)) {
            lines.add(line);
            reports.add(FiledReport(line, deadline: s.deadline));
          }
        }
      }
    } on Object {
      return const [];
    }
    return reports;
  }

  Future<String?> _closeYear(String org, ClosingYearStatus status) async {
    final year = status.year;
    // Closing the year first closes these months, taken from the server's plan
    // for December, not from a list the screen builds.
    final december = await ref
        .read(closingApiProvider)
        .plan(org, Period(year, 12));
    if (!mounted) return null;
    if (!await showCloseYearDialog(
      context,
      year: year,
      unclosed: december.feasible ? december.closes : const [],
      stale: [
        for (final m in status.months)
          if (m.status == ClosingMonthStatus.needsReclose) m.period,
      ],
      profile: _profile,
    )) {
      return null;
    }
    if (!mounted) return null;
    final ClosingRunResult result;
    final api = ref.read(closingApiProvider);
    // The closing of a year is a long operation of the server, a month a step:
    // its progress is read while the call waits for it.
    final poll = Timer.periodic(const Duration(seconds: 1), (_) async {
      try {
        final now = await api.yearProgress();
        if (mounted && now != null) _yearProgress.value = now;
      } on Object {
        // The progress is a hint: the call itself reports what failed.
      }
    });
    try {
      result = await api.closeYear(org, year);
    } finally {
      poll.cancel();
      _yearProgress.value = null;
      await _refresh(org);
    }
    if (!mounted) return null;
    await showClosingResultDialog(
      context,
      title: result.notClosed
          ? 'Рік не закрито: $year'
          : result.hasErrors
          ? 'Закриття $year року: є помилки'
          : 'Рік закрито: $year',
      sections: [
        RunSection(
          title: 'Закриття $year року',
          result: result,
          period: Period(year, 12),
        ),
      ],
      meta: _meta,
    );
    return null;
  }

  /// Page actions for the selected month and the year's loaded [status] (`null`
  /// while it loads).
  List<AppAction> _actions(String org, ClosingYearStatus? status) {
    final period = _selected;
    final previewBlocked = status == null
        ? 'Стан року ще завантажується'
        : previewBlockedReason(status, period);
    final reopenBlocked = status == null
        ? 'Стан року ще завантажується'
        : reopenBlockedReason(status, period);
    final beforeStart = status == null
        ? null
        : beforeStartReason(status, period);
    final reclose =
        status != null &&
        status.month(period).status == ClosingMonthStatus.needsReclose;
    final closed = status != null && yearClosed(status);
    final yearBefore = status != null && yearBeforeStart(status);
    // The reasons come from the server (`availableActions`): the page offers
    // what the methods accept and explains it in their words.
    final closeBlocked = status == null
        ? 'Стан року ще завантажується'
        : closeBlockedReason(status, period);
    final yearNotEnded = status == null ? null : yearCloseBlockedReason(status);
    return [
      AppAction(
        id: 'refresh',
        label: 'Оновити',
        icon: Icons.refresh,
        shortcut: AppCommands.refresh,
        run: () async {
          await _refresh(org);
          return null;
        },
      ),
      // The processors of the year (`processors` of `closing.month.list`):
      // «Перевірити собівартість».
      for (final p in _processors(org, _yearProcessors(status)))
        AppAction(
          id: p.id,
          label: p.label,
          icon: p.icon,
          run: () async {
            // Opens a page for the whole organization, not for a month.
            await p.open(null);
            return null;
          },
        ),
      AppAction(
        id: 'closeYear',
        label: closed ? '$_year рік закрито' : 'Закрити $_year рік',
        icon: Icons.event_available_outlined,
        primary: true,
        enabled:
            status != null && !closed && !yearBefore && yearNotEnded == null,
        disabledReason: yearBefore
            ? '$_year рік — до початку обліку: закривати його не потрібно'
            : closed
            ? 'Усі місяці $_year року закрито'
            : yearNotEnded,
        hint: 'Закрити всі незакриті місяці року і виконати річні перевірки',
        run: () => _closeYear(org, status!),
      ),
      AppAction(
        id: 'preview',
        label: 'Попередній перегляд',
        icon: Icons.visibility_outlined,
        // On a month that cannot be previewed, the key says why (ActionHost).
        shortcut: AppCommands.compute,
        enabled: previewBlocked == null,
        disabledReason: previewBlocked,
        hint: 'Розрахунок без збереження',
        run: () => _preview(org, status!),
      ),
      AppAction(
        id: 'closeMonth',
        label: reclose ? 'Перезакрити місяць' : 'Закрити місяць',
        icon: Icons.lock_outline,
        shortcut: AppCommands.submit,
        primary: true,
        enabled: closeBlocked == null,
        disabledReason: closeBlocked ?? beforeStart,
        run: () => _close(org, status!),
      ),
      // «Довідка-розрахунок закриття місяця» for the month on the page: the
      // print form of its «Закриття місяця» document. Ctrl+P prints it, as it
      // prints the current document on any page, so it is not available only
      // from the document journal.
      AppAction(
        id: 'printClosing',
        label: 'Довідка-розрахунок',
        icon: Icons.print_outlined,
        shortcut: AppCommands.print,
        enabled: _closingDocOf(status, period) != null,
        disabledReason: status == null
            ? 'Стан року ще завантажується'
            : 'Довідка-розрахунок — після закриття місяця',
        hint: 'Друк довідки-розрахунку закриття місяця',
        run: () => _printClosing(_closingDocOf(status, period)!),
      ),
      AppAction(
        id: 'reopen',
        label: 'Відкрити місяць',
        icon: Icons.lock_open_outlined,
        destructive: true,
        enabled: reopenBlocked == null,
        disabledReason: reopenBlocked,
        hint: 'Скасувати закриття місяця',
        run: () => _reopen(org, status!),
      ),
    ];
  }

  // --- build ---------------------------------------------------------------

  @override
  Widget build(BuildContext context) {
    ref.listen(workingPeriodProvider, (prev, next) {
      if (prev != next) _select(next);
    });
    final orgAsync = ref.watch(activeOrganizationProvider);
    if (orgAsync.isLoading && !orgAsync.hasValue) {
      return const LoadingIndicator();
    }
    if (orgAsync.hasError && !orgAsync.hasValue) {
      return PageFrame(
        title: 'Закриття періоду',
        child: ErrorPanel(
          error: orgAsync.error!,
          onRetry: () => ref.invalidate(organizationsProvider),
        ),
      );
    }
    final org = orgAsync.value;
    if (org == null || org.id == null) {
      return const PageFrame(
        title: 'Закриття періоду',
        child: EmptyState(
          icon: Icons.business_outlined,
          message: 'Немає організацій. Створіть організацію в довідниках.',
        ),
      );
    }
    final orgId = org.id!;
    if (_seekImpact) _seekReclose(orgId);
    final statusKey = (org: orgId, year: _year);
    // Drops the previews when the year is read again (a change to the books,
    // `closingFollows`, a page action, Ctrl+Shift+F5): a preview made earlier
    // may show figures the database no longer has.
    ref.listen(closingStatusProvider(statusKey), (prev, next) {
      if (next.hasValue && !identical(prev?.value, next.value)) {
        _previewed.clear();
      }
    });
    final status = ref.watch(closingStatusProvider(statusKey));
    final loaded = status.value?.year == _year ? status.value : null;
    return ActionHost(
      actions: _actions(orgId, loaded),
      child: FocusScope(
        child: PageFrame(
          title: 'Закриття періоду',
          subtitle: '${org.name} · $_year рік',
          actions: [
            _yearSwitcher(),
            // Puts the host's «Оновити» and «⋮» (the actions no button shows:
            // currently none) in one child, so that an empty «⋮» takes no
            // space.
            Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                ActionTarget(
                  ids: const {'refresh'},
                  child: ToolbarIconButton(
                    tooltip: AppCommands.withKey(
                      context,
                      'Оновити',
                      AppCommands.refresh,
                    ),
                    icon: Icons.refresh,
                    onPressed: () => unawaited(_refresh(orgId)),
                  ),
                ),
                const ActionMoreButton(),
              ],
            ),
            ActionButtons(
              only: [
                for (final p in _processors(orgId, _yearProcessors(loaded)))
                  p.id,
                'closeYear',
              ],
            ),
          ],
          child: AsyncView<ClosingYearStatus>(
            value: status,
            onRetry: () => unawaited(_refresh(orgId)),
            data: (s) => _body(orgId, s, reloading: status.isLoading),
          ),
        ),
      ),
    );
  }

  /// Selects, once, the first closed month that needs re-closing (the server's
  /// `from` in `closing.impact.start` with `months: 0`, without the dry run);
  /// if there is none, says so.
  void _seekReclose(String org) {
    final report = ref.watch(closingRecloseSeekProvider(org));
    final value = report.value;
    if (value == null && !report.hasError) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_seekImpact) return;
      setState(() {
        _seekImpact = false;
        final from = value?.from;
        if (from != null) {
          _selected = from;
          _step = null;
        } else {
          _noneToReclose = value?.upToDate ?? false;
        }
      });
    });
  }

  Widget _yearSwitcher() => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      ToolbarIconButton(
        key: const Key('closing-year-prev'),
        tooltip: AppCommands.withKey(
          context,
          'Попередній рік',
          const SingleActivator(LogicalKeyboardKey.pageUp),
        ),
        icon: Icons.chevron_left,
        onPressed: () => _select(Period(_year - 1, _selected.month)),
      ),
      withSemanticsId(
        'status:closing-year',
        Text(
          '$_year',
          key: const Key('closing-year'),
          style: const TextStyle(fontWeight: DsFontWeight.strong),
        ),
      ),
      ToolbarIconButton(
        key: const Key('closing-year-next'),
        tooltip: AppCommands.withKey(
          context,
          'Наступний рік',
          const SingleActivator(LogicalKeyboardKey.pageDown),
        ),
        icon: Icons.chevron_right,
        onPressed: () => _select(Period(_year + 1, _selected.month)),
      ),
    ],
  );

  /// [reloading]: the year is being read again (the old state stays on screen until the new one arrives), so the progress line runs.
  Widget _body(
    String org,
    ClosingYearStatus status, {
    bool reloading = false,
  }) => Builder(
    builder: (context) => ValueListenableBuilder<int>(
      // The running action's progress is hidden while it has a dialog open.
      valueListenable: DialogHost.openCount,
      builder: (context, _, _) => ValueListenableBuilder<(int, int?)?>(
        valueListenable: _yearProgress,
        builder: (context, progress, _) {
          final host = ActionHost.of(context);
          var busy = host.busy && !host.waitsForDialog
              ? _busyLabels[host.busyId]
              : null;
          if (busy != null && host.busyId == 'closeYear') {
            if (progress case (final done, final total)) {
              busy = total == null
                  ? 'Закриття року… виконано кроків: $done'
                  : 'Закриття року… крок ${done + 1} з $total';
            }
          }
          return _yearBody(context, org, status, busy, reloading: reloading);
        },
      ),
    ),
  );

  Widget _yearBody(
    BuildContext context,
    String org,
    ClosingYearStatus status,
    String? busy, {
    bool reloading = false,
  }) {
    final scheme = Theme.of(context).colorScheme;
    final month = status.month(_selected);
    // Alt+PgUp / Alt+PgDn switch «Кроки закриття» and «Що зміниться після
    // перезакриття» from anywhere on the page: the grid of the months too
    final tabbed =
        beforeStartReason(status, month.period) == null &&
        (month.status.canReopen || _impact);
    return TabKeys.controlled(
      count: tabbed ? 2 : 1,
      selected: tabbed && _impact ? 1 : 0,
      onSelected: (i) => setState(() => _impact = i == 1),
      child: _yearColumn(context, org, status, month, busy, scheme, reloading),
    );
  }

  /// A phone, in portrait or landscape (a phone-sized window, as for forms:
  /// `FormBody.flowsIn`): the page is a single scroll with the months, the
  /// month, its steps and the step's diagnostics stacked, each as tall as its
  /// content (at 390 px the steps must be visible, and in landscape they must
  /// not end up below the edge).
  bool get _phone => FormBody.flowsIn(context);

  Widget _yearColumn(
    BuildContext context,
    String org,
    ClosingYearStatus status,
    ClosingMonth month,
    String? busy,
    ColorScheme scheme,
    bool reloading,
  ) {
    if (_phone) {
      return LayoutBuilder(
        builder: (context, box) => SingleChildScrollView(
          key: ClosingPage.phoneScrollKey,
          child: _yearParts(
            context,
            org,
            status,
            month,
            busy,
            scheme,
            reloading,
            pane: box.maxHeight,
          ),
        ),
      );
    }
    return _yearParts(context, org, status, month, busy, scheme, reloading);
  }

  /// The months, the year summary and the month. [pane] is the height of the
  /// phone's scroll ([_phone]) and `null` elsewhere, where the month takes the
  /// rest of the page.
  Widget _yearParts(
    BuildContext context,
    String org,
    ClosingYearStatus status,
    ClosingMonth month,
    String? busy,
    ColorScheme scheme,
    bool reloading, {
    double? pane,
  }) {
    final panel = _monthPanel(context, org, status, month, busy, pane: pane);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: pane == null ? MainAxisSize.max : MainAxisSize.min,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            DsPage.gutter,
            DsSpace.lg,
            DsPage.gutter,
            DsSpace.xs,
          ),
          child: Focus(
            focusNode: _gridFocus,
            autofocus: true,
            onKeyEvent: (_, e) => _onGridKey(e),
            child: ListenableBuilder(
              listenable: _gridFocus,
              builder: (context, _) => DecoratedBox(
                decoration: BoxDecoration(
                  borderRadius: BorderRadius.circular(
                    DsShape.of(context).radiusCard,
                  ),
                  border: Border.all(
                    color: _gridFocus.hasFocus
                        ? scheme.primary.withValues(alpha: 0.4)
                        : Colors.transparent,
                  ),
                ),
                child: ClosingMonthGrid(
                  status: status,
                  selected: _selected,
                  onSelect: (p) {
                    _gridFocus.requestFocus();
                    _select(p);
                  },
                ),
              ),
            ),
          ),
        ),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsPage.gutter),
          child: withSemanticsId(
            'status:closing-year-summary',
            Text(
              '${closedCountText(status)}'
              '${status.lastClosed == null ? '' : ' · останній закритий: ${status.lastClosed!.period.label}'}'
              '${accountingStartNote(status) == null ? '' : ' · ${accountingStartNote(status)}'}',
              key: const Key('closing-year-summary'),
              style: TextStyle(
                color: scheme.onSurfaceVariant,
                fontSize: DsFontSize.caption,
              ),
            ),
          ),
        ),
        BusyBar(busy: busy != null || reloading),
        if (pane == null) Expanded(child: panel) else panel,
      ],
    );
  }

  Widget _monthPanel(
    BuildContext context,
    String org,
    ClosingYearStatus status,
    ClosingMonth month,
    String? busy, {
    double? pane,
  }) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final meta = ref.watch(closingStepsByCodeProvider);
    final stepsMeta = ref.watch(closingStepsMetaProvider).value ?? const [];
    final beforeStart = beforeStartReason(status, month.period);
    // The steps of the month come with `closing.month.get` (the list of the
    // year has only their counts).
    final detail = beforeStart != null
        ? null
        : ref.watch(closingMonthProvider((org: org, period: month.period)));
    final loaded = detail?.value;
    final all = loaded != null && loaded.steps.isNotEmpty
        ? loaded.steps
        : beforeStart != null
        ? const <ClosingStepState>[]
        : plannedSteps(stepsMeta, month.period);
    // Steps of modules the organization does not use (ФОП steps of a
    // general-system ТОВ, production, retail) that did nothing are folded
    // into one line.
    final split = splitApplicableSteps(all);
    final hidden = split.hidden;
    final steps = _showNotApplicable ? all : split.shown;
    final firstError = steps.indexWhere(
      (s) => s.status == ClosingStepStatus.error || s.counts.errors > 0,
    );
    final stepIndex = steps.isEmpty
        ? -1
        : (_step ?? (firstError >= 0 ? firstError : 0)).clamp(
            0,
            steps.length - 1,
          );
    final step = stepIndex < 0 ? null : steps[stepIndex];
    // A step not run yet: what the last preview of the month found.
    final previewedStep =
        step == null || step.status != ClosingStepStatus.pending
        ? null
        : _previewed[month.period]?.steps
              .where((s) => s.code == step.code)
              .firstOrNull;
    final lock = month.lockDate;
    // Shows next to the month's steps what re-closing a closed month would
    // change (`closing.impact.start`).
    final impactTab =
        beforeStart == null && (month.status.canReopen || _impact);
    final showImpact = impactTab && _impact;
    final content = AppTabSwitch(
      // «Кроки закриття» / what re-closing would change: the motion of a tab
      index: showImpact ? 1 : 0,
      child: showImpact
          ? _impactPanel(org, month)
          : _stepsPanel(
              context,
              org,
              month,
              detail,
              loaded,
              beforeStart,
              steps,
              hidden,
              stepIndex,
              step,
              previewedStep,
              meta,
              phone: pane != null,
            ),
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        DsPage.gutter,
        DsSpace.md,
        DsPage.gutter,
        DsPage.gutter,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: pane == null ? MainAxisSize.max : MainAxisSize.min,
        children: [
          Wrap(
            spacing: 8,
            runSpacing: 8,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Icon(
                monthStatusIcon(month.status),
                color: scheme.toneColor(monthStatusTone(month.status)),
              ),
              // The month shown and its state: `status:month-title`,
              // `status:month-lock`, `status:closing-busy`.
              withSemanticsId(
                'status:month-title',
                SectionTitle(
                  '${month.period.label} — ${month.status.label}',
                  key: const Key('month-title'),
                ),
              ),
              if (lock != null && lock.isNotEmpty)
                withSemanticsId(
                  'status:month-lock',
                  Text(
                    'Дата заборони редагування: ${Fmt.date(lock)}',
                    style: TextStyle(color: scheme.onSurfaceVariant),
                  ),
                ),
              if (busy != null)
                withSemanticsId(
                  'status:closing-busy',
                  Text(
                    busy,
                    key: const Key('closing-busy'),
                    style: TextStyle(color: scheme.primary),
                  ),
                ),
              const SizedBox(width: DsSpace.xl),
              const ActionButtons(only: ['preview', 'closeMonth', 'reopen']),
              _reportsMenu(month.period),
              // Adds the modules' buttons (the profit tax regime).
              ..._extensions.monthActions(
                ClosingMonthContext(
                  context: context,
                  ref: ref,
                  org: org,
                  profile: _profile,
                  period: month.period,
                ),
              ),
            ],
          ),
          // Why the month needs the accountant: what changed after its closing,
          // or why the program left it after an update.
          if (month.note case final note? when note.text.isNotEmpty) ...[
            const SizedBox(height: 8),
            withSemanticsId(
              'status:month-note',
              NoticeBanner(
                key: const Key('month-note'),
                tone: StatusTone.warning,
                dense: true,
                text: note.text,
              ),
            ),
          ],
          const SizedBox(height: 8),
          if (impactTab) ...[
            AppTabBar(
              key: const Key('closing-tabs'),
              dense: true,
              tabs: [
                const AppTab('Кроки закриття', key: Key('closing-tab-steps')),
                AppTab(
                  impactTitle,
                  key: const Key('closing-tab-impact'),
                  icon: month.status == ClosingMonthStatus.needsReclose
                      ? Icons.difference_outlined
                      : null,
                ),
              ],
              selected: showImpact ? 1 : 0,
              onSelected: (i) => setState(() => _impact = i == 1),
            ),
            const SizedBox(height: 6),
          ],
          if (pane == null)
            Expanded(child: content)
          // On a phone, the steps and diagnostics take their natural height.
          // The impact report is a separate grid, as tall as the scroll leaves
          // room for (a strip of the page stays visible to scroll by).
          else if (showImpact)
            SizedBox(
              height: math.max(DsForm.tableMinHeight, pane - FormBody.flowGrip),
              child: content,
            )
          else
            content,
        ],
      ),
    );
  }

  /// «Що зміниться після перезакриття» of [month].
  Widget _impactPanel(String org, ClosingMonth month) {
    final scheme = Theme.of(context).colorScheme;
    if (!month.status.canReopen) {
      return Center(
        child: withSemanticsId(
          'status:closing-impact-none',
          Text(
            _noneToReclose
                ? 'Закриті місяці не потребують перезакриття: після закриття '
                      'документи не змінювались. Звіт впливу показує, що '
                      'зміниться, коли документ закритого місяця змінено '
                      'заднім числом.'
                : '${month.period.label} не закрито: звіт впливу '
                      'перезакриття будується для закритих місяців.',
            key: const Key('closing-impact-none'),
            textAlign: TextAlign.center,
            style: TextStyle(color: scheme.onSurfaceVariant),
          ),
        ),
      );
    }
    return Card(
      clipBehavior: Clip.antiAlias,
      child: ClosingImpactPanel(
        key: ValueKey('impact-panel-${month.period}'),
        org: org,
        period: month.period,
      ),
    );
  }

  Widget _stepsPanel(
    BuildContext context,
    String org,
    ClosingMonth month,
    AsyncValue<ClosingMonth>? detail,
    ClosingMonth? loaded,
    String? beforeStart,
    List<ClosingStepState> steps,
    List<ClosingStepState> hidden,
    int stepIndex,
    ClosingStepState? step,
    ClosingStepState? previewedStep,
    Map<String, ClosingStepDef> meta, {
    bool phone = false,
  }) {
    final scheme = Theme.of(context).colorScheme;
    final stepProcessors = [
      for (final p in _processors(org, step?.processors ?? const []))
        keyedAction(
          TextButton.icon(
            key: Key(p.id),
            onPressed: () => unawaited(p.open(month.period)),
            icon: Icon(p.icon),
            label: Text(p.label),
          ),
        ),
    ];
    return Builder(
      builder: (context) =>
          // Steps ↔ diagnostics with a draggable divider;
          // the share is kept as `split.closing.diag`.
          detail != null && loaded == null
          ? AsyncView<ClosingMonth>(
              value: detail,
              onRetry: () => ref.invalidate(
                closingMonthProvider((org: org, period: month.period)),
              ),
              data: (_) => const SizedBox.shrink(),
            )
          : beforeStart != null
          ? Center(
              child: withSemanticsId(
                'status:closing-before-start',
                Text(
                  '$beforeStart: залишки на початок обліку введено '
                  'документом «Введення залишків»',
                  key: const Key('closing-before-start'),
                  textAlign: TextAlign.center,
                  style: TextStyle(color: scheme.onSurfaceVariant),
                ),
              ),
            )
          : _stepsLayout(
              phone: phone,
              steps: Padding(
                padding: const EdgeInsets.only(right: 4),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  mainAxisSize: phone ? MainAxisSize.min : MainAxisSize.max,
                  children: [
                    _grow(
                      phone,
                      Card(
                        clipBehavior: Clip.antiAlias,
                        child: ClosingStepsTable(
                          key: ValueKey(
                            'steps-${month.period}-${steps.length}',
                          ),
                          steps: steps,
                          meta: meta,
                          showRanAt: true,
                          // On a phone, every step is shown, within the page's
                          // scroll.
                          maxVisibleRows: phone ? steps.length : null,
                          notApplicable: _showNotApplicable
                              ? {for (final s in hidden) s.code}
                              : const {},
                          initialSelected: stepIndex < 0 ? 0 : stepIndex,
                          onSelectionChanged: (i) => setState(() => _step = i),
                        ),
                      ),
                    ),
                    if (hidden.isNotEmpty)
                      Row(
                        children: [
                          Expanded(
                            child: withSemanticsId(
                              'status:closing-not-applicable',
                              Text(
                                notApplicableSummary(hidden),
                                key: const Key('closing-not-applicable'),
                                style: TextStyle(
                                  color: scheme.onSurfaceVariant,
                                  fontSize: DsFontSize.caption,
                                ),
                              ),
                            ),
                          ),
                          keyedAction(
                            TextButton(
                              key: const Key('closing-not-applicable-toggle'),
                              onPressed: () => setState(() {
                                _showNotApplicable = !_showNotApplicable;
                                _step = null;
                              }),
                              child: Text(
                                _showNotApplicable ? 'Сховати' : 'Показати',
                              ),
                            ),
                          ),
                        ],
                      ),
                  ],
                ),
              ),
              diagnostics: Padding(
                padding: const EdgeInsets.only(left: 4),
                child: Card(
                  clipBehavior: Clip.antiAlias,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    mainAxisSize: phone ? MainAxisSize.min : MainAxisSize.max,
                    children: [
                      Container(
                        height: 30,
                        padding: const EdgeInsets.symmetric(horizontal: 10),
                        alignment: Alignment.centerLeft,
                        color: scheme.surfaceContainerHigh,
                        child: Row(
                          children: [
                            Expanded(
                              child: withSemanticsId(
                                'status:diagnostics-title',
                                Text(
                                  step == null
                                      ? 'Діагностика'
                                      : 'Діагностика: ${step.displayLabel(meta)}',
                                  key: const Key('diagnostics-title'),
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: const TextStyle(
                                    fontWeight: DsFontWeight.strong,
                                    fontSize: DsFontSize.caption,
                                  ),
                                ),
                              ),
                            ),
                            // The processors of the step (`processors`):
                            // «Розрахунок за активами» of the depreciation; on
                            // a phone under the title.
                            if (!phone) ...stepProcessors,
                          ],
                        ),
                      ),
                      if (phone && stepProcessors.isNotEmpty)
                        Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: DsSpace.sm,
                          ),
                          child: Wrap(children: stepProcessors),
                        ),
                      if (previewedStep != null)
                        Padding(
                          key: const Key('diagnostics-previewed'),
                          padding: const EdgeInsets.fromLTRB(10, 6, 10, 0),
                          child: withSemanticsId(
                            'status:diagnostics-previewed',
                            Text(
                              'Крок ще не виконувався. За попереднім '
                              'переглядом: ${previewedStep.status.label.toLowerCase()}'
                              '${previewedStep.entries.isEmpty ? '' : ', проводок ${previewedStep.entries.length}'}',
                              style: TextStyle(
                                color: scheme.onSurfaceVariant,
                                fontSize: DsFontSize.caption,
                              ),
                            ),
                          ),
                        ),
                      _grow(
                        phone,
                        step == null
                            ? const EmptyState(
                                message: 'Кроки закриття не зареєстровано',
                              )
                            : DiagnosticList(
                                // `grid:closing.diagnostics/<p>`
                                semanticsId: 'closing.diagnostics',
                                shrinkWrap: phone,
                                diagnostics:
                                    previewedStep?.diagnostics ??
                                    step.diagnostics,
                                period: month.period,
                                checked:
                                    previewedStep != null ||
                                    step.status != ClosingStepStatus.pending,
                                emptyText: previewedStep != null
                                    ? 'Зауважень немає'
                                    : step.status == ClosingStepStatus.pending
                                    ? 'Крок ще не виконувався'
                                    : 'Зауважень немає',
                              ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
    );
  }

  /// The month's steps and the step's diagnostics: side by side with a divider;
  /// on a phone stacked, each as tall as its content, within the page's scroll.
  Widget _stepsLayout({
    required bool phone,
    required Widget steps,
    required Widget diagnostics,
  }) {
    if (phone) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          steps,
          const SizedBox(height: DsSpace.md),
          diagnostics,
        ],
      );
    }
    // Steps ↔ diagnostics with a draggable divider;
    // the share is kept as `split.closing.diag`.
    return SplitPane(
      id: 'closing.diag',
      axis: Axis.horizontal,
      // Step names need the room; diagnostics are short.
      initialSecond: 0.4,
      minFirst: 420,
      minSecond: 280,
      collapsible: false,
      first: steps,
      second: diagnostics,
    );
  }

  /// [child] fills the rest of its column; on a phone it is as tall as its
  /// content.
  static Widget _grow(bool phone, Widget child) =>
      phone ? child : Expanded(child: child);

  Widget _reportsMenu(Period period) {
    final reports = ref.watch(reportsMetaProvider).value ?? const [];
    final byCode = {for (final r in reports) r.code: r};
    // Lists the reports of the page and of the modules (closingPage) in menu
    // order, leaving out any report the server does not have.
    final available = [
      for (final r in _extensions.reports)
        if (byCode[r.code] case final meta?) (meta, r.label),
    ];
    // `action:closing-reports`, its entries `action:closing-report-<code>`
    return withSemanticsId(
      'action:closing-reports',
      _reportsButton(period, available),
    );
  }

  Widget _reportsButton(Period period, List<(ReportMeta, String)> available) {
    // Puts «Довідка-розрахунок закриття місяця» first: the page's
    // `printClosing` action (Ctrl+P), offered here too because the closing
    // reports in BAS start with it.
    final host = ActionHost.maybeOf(context);
    final print = host?.actions
        .where((a) => a.id == 'printClosing' && a.enabled)
        .firstOrNull;
    return PopupMenuButton<Object>(
      key: const Key('closing-reports'),
      tooltip: 'Звіти за місяць',
      enabled: available.isNotEmpty || print != null,
      onSelected: (entry) {
        if (entry case final ReportMeta meta) {
          unawaited(
            context.push(
              AppRoutes.report(
                meta.code,
                params: periodReportParams(meta, period),
                run: true,
              ),
            ),
          );
        } else {
          unawaited(host?.run('printClosing'));
        }
      },
      // The keyboard walks the menu opened by a click too.
      itemBuilder: (context) => [
        ArrowMenu(
          entries: [
            if (print != null)
              PopupMenuItem<Object>(
                value: print.id,
                child: withSemanticsId(
                  'action:closing-report-print',
                  Text(
                    AppCommands.withKey(
                      context,
                      'Довідка-розрахунок закриття місяця',
                      AppCommands.print,
                    ),
                  ),
                ),
              ),
            for (final (meta, label) in available)
              PopupMenuItem<Object>(
                value: meta,
                child: withSemanticsId(
                  'action:closing-report-${meta.code}',
                  Text(label),
                ),
              ),
          ],
        ),
      ],
      child: const Padding(
        padding: EdgeInsets.symmetric(horizontal: 8, vertical: 6),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(Icons.table_chart_outlined, size: 18),
            SizedBox(width: 4),
            Text('Звіти'),
            Icon(Icons.arrow_drop_down, size: 18),
          ],
        ),
      ),
    );
  }
}
