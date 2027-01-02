import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/format/period.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/dense_table/dense_table.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/error_view/error_view.dart';
import 'closing_models.dart';
import 'diagnostic_view.dart';

/// The mark of the state of [s]: the check mark stands beside a step that was
/// done and beside a check that passed, a dash beside a step that had no data.
IconData stepStatusIcon(ClosingStepState s) => switch (s.status) {
  ClosingStepStatus.done => DsIcons.check,
  ClosingStepStatus.skipped => s.check ? DsIcons.check : DsIcons.remove,
  ClosingStepStatus.error => DsIcons.error,
  ClosingStepStatus.pending => DsIcons.clock,
};

StatusTone stepStatusTone(ClosingStepState s) => switch (s.status) {
  ClosingStepStatus.done => StatusTone.success,
  ClosingStepStatus.skipped =>
    s.check ? StatusTone.success : StatusTone.neutral,
  ClosingStepStatus.pending => StatusTone.neutral,
  ClosingStepStatus.error => StatusTone.error,
};

/// The state of a closing step in its grid column.
class StepStatusBadge extends StatelessWidget {
  const StepStatusBadge({super.key, required this.step});

  final ClosingStepState step;

  @override
  Widget build(BuildContext context) => StatusBadge(
    tone: stepStatusTone(step),
    icon: stepStatusIcon(step),
    label: step.statusLabel,
  );
}

/// Status text of a step whose module does not apply to the organization.
const notApplicableLabel = 'Не застосовується';

/// Diagnostic counts with severity colors (`1 помилка, 2 попередження`).
class CountsText extends StatelessWidget {
  const CountsText({super.key, required this.counts});

  final DiagnosticCounts counts;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    if (counts.isEmpty) {
      return Text('—', style: TextStyle(color: scheme.onSurfaceVariant));
    }
    final tone = counts.errors > 0
        ? StatusTone.error
        : counts.warnings > 0
        ? StatusTone.warning
        : StatusTone.neutral;
    final style = DsText.body(context).copyWith(color: scheme.toneColor(tone));
    return Text(
      counts.summary,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: counts.errors > 0 ? style.strong : style,
    );
  }
}

/// Dense table of closing steps (month status or run result).
class ClosingStepsTable extends StatelessWidget {
  const ClosingStepsTable({
    super.key,
    required this.steps,
    required this.meta,
    this.onSelectionChanged,
    this.initialSelected = 0,
    this.showMovements = false,
    this.showRanAt = false,
    this.autofocus = false,
    this.focusNode,
    this.notApplicable = const {},
    this.maxVisibleRows,
    this.onActivate,
    this.semanticsId = 'closing.steps',
  });

  /// The table's name in the semantics tree: `grid:<semanticsId>`; the step at
  /// position `p` is `grid:<semanticsId>/<p>`, and its cells are
  /// `grid:<semanticsId>/<p>/<column>`: `step`, `status`, `diagnostics` and,
  /// when shown, `entries`, `movements`, `ranAt`.
  final String semanticsId;

  /// Enter, F2 or a double click on a step (the run result scrolls to its
  /// diagnostics and entries).
  final ValueChanged<ClosingStepState>? onActivate;

  /// [DenseTable.maxVisibleRows]: sized by its rows inside a scrolling page.
  final int? maxVisibleRows;

  /// Codes of the steps shown as «Не застосовується» (not applicable to the
  /// organization) instead of their status.
  final Set<String> notApplicable;

  final List<ClosingStepState> steps;
  final Map<String, ClosingStepDef> meta;
  final ValueChanged<int>? onSelectionChanged;
  final int initialSelected;
  final bool showMovements;
  final bool showRanAt;
  final bool autofocus;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    return DenseTable<ClosingStepState>(
      rows: steps,
      semanticsId: semanticsId,
      autofocus: autofocus,
      focusNode: focusNode,
      initialSelected: initialSelected,
      emptyText: 'Кроків закриття немає',
      maxVisibleRows: maxVisibleRows,
      onSelectionChanged: onSelectionChanged == null
          ? null
          : (i, _) => onSelectionChanged!(i),
      onActivate: onActivate == null ? null : (_, s) => onActivate!(s),
      columns: [
        GridColumn(
          id: 'no',
          role: ColumnRole.amount,
          label: '№',
          value: (s) => '${steps.indexOf(s) + 1}',
        ),
        GridColumn(
          id: 'step',
          role: ColumnRole.name,
          label: 'Крок',
          value: (s) => s.displayLabel(meta),
          flex: 4,
        ),
        GridColumn(
          role: ColumnRole.status,
          id: 'status',
          label: 'Статус',
          value: (s) => notApplicable.contains(s.code)
              ? notApplicableLabel
              : s.statusLabel,
          builder: (context, s) => notApplicable.contains(s.code)
              ? Text(
                  notApplicableLabel,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    color: Theme.of(context).colorScheme.outline,
                  ),
                )
              : StepStatusBadge(step: s),
        ),
        if (showMovements) ...[
          GridColumn(
            role: ColumnRole.amount,
            id: 'entries',
            label: 'Проводок',
            value: (s) => s.movements == null ? '' : '${s.entries.length}',
          ),
          GridColumn(
            role: ColumnRole.amount,
            id: 'movements',
            label: 'Рухів регістрів',
            value: (s) => s.registerMovements?.toString() ?? '',
          ),
        ],
        if (showRanAt)
          GridColumn(
            role: ColumnRole.code,
            id: 'ranAt',
            label: 'Виконано',
            value: (s) => Fmt.dateTime(s.ranAt),
          ),
        GridColumn(
          id: 'diagnostics',
          label: 'Діагностика',
          value: (s) => skipNote(s) ?? s.counts.summary,
          // The texts behind the counts.
          tooltip: (s) => [for (final d in s.diagnostics) d.message].join('\n'),
          builder: (context, s) => switch (skipNote(s)) {
            final note? => Text(
              note,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(color: Theme.of(context).colorScheme.outline),
            ),
            null => CountsText(counts: s.counts),
          },
          flex: 3,
        ),
      ],
    );
  }
}

/// Why a skipped step without diagnostics did nothing (the server's
/// `skipReason`), shown in the column «Діагностика» instead of «—».
String? skipNote(ClosingStepState s) =>
    s.status == ClosingStepStatus.skipped && s.diagnostics.isEmpty
    ? s.skipReason
    : null;

/// One-line summary of a run: `Кроків: 7 · виконано 5 · пропущено 2 · …`. Steps
/// hidden as not applicable to the organization ([notApplicable]) are counted
/// separately, so «пропущено» counts only steps that could run but had nothing
/// to do.
String runSummary(ClosingRunResult r, {Set<String> notApplicable = const {}}) {
  final split = splitApplicableSteps(r.steps, notApplicable);
  int count(ClosingStepStatus s) =>
      split.shown.where((x) => x.status == s).length;
  final parts = <String>[
    'Кроків: ${split.shown.length}',
    'виконано ${count(ClosingStepStatus.done)}',
    'пропущено ${count(ClosingStepStatus.skipped)}',
    if (count(ClosingStepStatus.error) > 0)
      'з помилкою ${count(ClosingStepStatus.error)}',
    if (count(ClosingStepStatus.pending) > 0)
      'не виконано ${count(ClosingStepStatus.pending)}',
    'проводок ${r.entries}',
    'рухів регістрів ${r.registerMovements}',
    if (split.hidden.isNotEmpty) 'не застосовуються ${split.hidden.length}',
  ];
  return parts.join(' · ');
}

/// Result of one closing run (a month or the year): summary, step table and
/// diagnostics grouped by step, then year-end checks. Enter (or a double click)
/// on a step in the table scrolls to its diagnostics and entries, so that
/// counts like «4 попередження» are not all the user sees.
class ClosingRunSection extends StatefulWidget {
  const ClosingRunSection({
    super.key,
    required this.title,
    required this.result,
    required this.meta,
    this.period,
    this.onNavigate,
    this.notApplicable = const {},
    this.notApplicableNote,
    this.semanticsId,
  });

  /// The name of the section in the semantics tree (`closing.run.2026-10`): its
  /// title is `status:<id>.title`, the summary `status:<id>.summary`, the error
  /// of the run `status:<id>.error`, the steps `grid:<id>.steps` (cells as in
  /// [ClosingStepsTable]), the diagnostics of a step
  /// `grid:<id>.<step>.diagnostics`, its entries `grid:<id>.<step>.entries`
  /// (cells `dr`, `cr`, `amount`, `content`), the year-end checks
  /// `grid:<id>.checks`. With `null` the name is `closing.run.` and the period
  /// (`closing.run.result` without one).
  final String? semanticsId;

  final String title;
  final ClosingRunResult result;
  final Map<String, ClosingStepDef> meta;
  final Period? period;
  final VoidCallback? onNavigate;

  /// Codes of the steps whose module does not apply to the organization:
  /// when they did nothing they are not listed ([isHiddenNotApplicable]).
  final Set<String> notApplicable;

  /// Text for the hidden steps ([notApplicableSummary]).
  final String? notApplicableNote;

  @override
  State<ClosingRunSection> createState() => _ClosingRunSectionState();
}

class _ClosingRunSectionState extends State<ClosingRunSection> {
  final _details = <String, GlobalKey>{};

  GlobalKey _detailKey(String code) =>
      _details.putIfAbsent(code, () => GlobalKey(debugLabel: 'step-$code'));

  void _show(ClosingStepState s) {
    final target = _details[s.code]?.currentContext;
    if (target == null) {
      showInfoSnack(
        context,
        '${s.displayLabel(widget.meta)}: зауважень і проводок немає',
      );
      return;
    }
    unawaited(
      Scrollable.ensureVisible(
        target,
        duration: DsMotion.of(context, DsDuration.scroll),
        curve: DsMotion.standard,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final result = widget.result;
    final meta = widget.meta;
    final period = widget.period;
    final onNavigate = widget.onNavigate;
    final notApplicable = widget.notApplicable;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final split = splitApplicableSteps(result.steps, notApplicable);
    final steps = split.shown;
    final id =
        widget.semanticsId ?? 'closing.run.${period?.toString() ?? 'result'}';
    final withDetails = [
      for (final s in steps)
        if (s.diagnostics.isNotEmpty || s.entries.isNotEmpty) s,
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            StatusGlyph(
              result.hasErrors ? DsIcons.error : DsIcons.check,
              color: scheme.error,
              size: DsSize.iconLg,
            ),
            const SizedBox(width: 8),
            Expanded(
              child: withSemanticsId(
                'status:$id.title',
                Text(widget.title, style: DsText.title(context)),
              ),
            ),
          ],
        ),
        Padding(
          padding: const EdgeInsets.only(top: 2, bottom: 6, left: 28),
          child: withSemanticsId(
            'status:$id.summary',
            Text(
              runSummary(result, notApplicable: notApplicable),
              style: TextStyle(color: scheme.onSurfaceVariant),
            ),
          ),
        ),
        if (result.error case final error? when error.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(bottom: 6, left: 28),
            child: withSemanticsId(
              'status:$id.error',
              Text(
                error,
                key: const Key('closing-run-error'),
                style: TextStyle(color: scheme.error),
              ),
            ),
          ),
        if (withDetails.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(bottom: 6, left: 28),
            child: Text(
              AppCommands.byInput(
                context,
                keys:
                    'Діагностика й проводки кроків — під таблицею: Enter або '
                    'подвійне клацання на кроці переходить до них',
                touch:
                    'Діагностика й проводки кроків — під таблицею: '
                    'торкніться кроку, щоб перейти до них',
              ),
              key: const Key('closing-details-hint'),
              style: TextStyle(
                color: scheme.onSurfaceVariant,
                fontSize: DsFontSize.caption,
              ),
            ),
          ),
        DsCard(
          clipBehavior: Clip.antiAlias,
          child: ClosingStepsTable(
            semanticsId: '$id.steps',
            steps: steps,
            meta: meta,
            showMovements: true,
            maxVisibleRows: steps.length,
            onActivate: _show,
          ),
        ),
        if (split.hidden.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: 4, left: 4),
            child: Text(
              widget.notApplicableNote ??
                  'Не застосовуються до організації: ${split.hidden.length}',
              key: const Key('closing-not-applicable'),
              style: TextStyle(
                color: scheme.onSurfaceVariant,
                fontSize: DsFontSize.caption,
              ),
            ),
          ),
        for (final s in withDetails) ...[
          Padding(
            key: _detailKey(s.code),
            padding: const EdgeInsets.only(top: 10, bottom: 4),
            child: Text(
              s.displayLabel(meta),
              style: const TextStyle(fontWeight: DsFontWeight.strong),
            ),
          ),
          if (s.diagnostics.isNotEmpty)
            DiagnosticList(
              semanticsId: '$id.${s.code}.diagnostics',
              diagnostics: s.diagnostics,
              period: period,
              onNavigate: onNavigate,
              shrinkWrap: true,
            ),
          if (s.entries.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: DsCard(
                clipBehavior: Clip.antiAlias,
                child: ClosingEntriesTable(
                  key: Key('closing-entries-${s.code}'),
                  semanticsId: '$id.${s.code}.entries',
                  entries: s.entries,
                ),
              ),
            ),
        ],
        if (result.checks.isNotEmpty) ...[
          const Padding(
            padding: EdgeInsets.only(top: 10, bottom: 4),
            child: Text(
              'Контрольні перевірки',
              style: TextStyle(fontWeight: DsFontWeight.strong),
            ),
          ),
          DiagnosticList(
            semanticsId: '$id.checks',
            diagnostics: result.checks,
            period: period,
            onNavigate: onNavigate,
            shrinkWrap: true,
          ),
        ],
      ],
    );
  }
}

/// The GL entries a closing step wrote (a preview shows them before the
/// closing saves anything): Дт, Кт, сума, зміст.
class ClosingEntriesTable extends StatelessWidget {
  const ClosingEntriesTable({
    super.key,
    required this.entries,
    this.semanticsId,
  });

  final List<ClosingEntry> entries;

  /// The table's name in the semantics tree: `grid:<semanticsId>`; the entry at
  /// position `p` is `grid:<semanticsId>/<p>`, and its cells are
  /// `grid:<semanticsId>/<p>/<column>` (`dr`, `cr`, `amount`, `content`).
  final String? semanticsId;

  static String _account(String code, String name) =>
      name.isEmpty ? code : '$code $name';

  @override
  Widget build(BuildContext context) => DenseTable<ClosingEntry>(
    rows: entries,
    semanticsId: semanticsId,
    maxVisibleRows: entries.length,
    emptyText: 'Проводок немає',
    columns: [
      GridColumn(
        id: 'dr',
        label: 'Дт',
        value: (e) => _account(e.dr, e.drName),
        flex: 2,
      ),
      GridColumn(
        id: 'cr',
        label: 'Кт',
        value: (e) => _account(e.cr, e.crName),
        flex: 2,
      ),
      GridColumn(
        role: ColumnRole.amount,
        id: 'amount',
        label: 'Сума',
        value: (e) => Fmt.amount(e.amount),
      ),
      GridColumn(
        id: 'content',
        label: 'Зміст',
        value: (e) => e.content,
        flex: 4,
      ),
    ],
  );
}
