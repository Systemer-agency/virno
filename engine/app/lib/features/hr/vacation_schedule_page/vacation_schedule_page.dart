import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/server_permits.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_target/action_target.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import '../../print/print_actions.dart';
import '../hr_api.dart';
import '../year_strip.dart';

/// Report «Виконання графіка відпусток» (facts and state of the rows).
const _progressReport = 'hr.vacation_schedule_progress';

/// A vacation schedule row with its actuals.
class VacationPlanLine {
  const VacationPlanLine({
    required this.doc,
    required this.docNumber,
    required this.row,
    this.factStart,
    this.factDays,
    this.state,
    this.stateLabel = '',
    this.conflict = false,
  });

  final String doc;
  final String docNumber;
  final JsonMap row;
  final String? factStart;
  final int? factDays;

  /// `ok` / `notice_overdue` / `not_taken` / `moved` / `planned`.
  final String? state;
  final String stateLabel;

  /// Overlaps another planned vacation of the same employee.
  final bool conflict;

  String get employee => row['employee']?.toString() ?? '';
  String get name => row[r'employee$']?.toString() ?? '';
  String? get kind => row['vacationKind']?.toString();
  String get kindLabel => row[r'vacationKind$']?.toString() ?? '';
  String? get plannedStart => row['plannedStart']?.toString();
  String? get plannedEnd => row['plannedEnd']?.toString();
  int? get days => JsonReader(row).optInt('days');
  String? get notifyBy => row['notifyBy']?.toString();
  String? get notifiedOn => row['notifiedOn']?.toString();

  String? get factEnd {
    final s = DateTime.tryParse(factStart ?? '');
    final d = factDays;
    if (s == null || d == null || d <= 0) return null;
    return Fmt.iso(DateTime(s.year, s.month, s.day + d - 1));
  }

  List<YearSpan> get spans => [
    if (plannedStart case final f? when plannedEnd != null)
      YearSpan(
        from: f,
        to: plannedEnd!,
        kind: YearSpanKind.planned,
        conflict: conflict,
        label: kindLabel,
      ),
    if (factStart case final f? when factEnd != null)
      YearSpan(from: f, to: factEnd!, label: kindLabel),
  ];
}

/// The tone of a schedule row's state. The report gives the state as a bare
/// string (`hr_vacation_schedule_progress.state`), not as a value of a model
/// enum with an `outcome`.
StatusTone vacationStateTone(String? state) => switch (state) {
  'ok' => StatusTone.success,
  'notice_overdue' => StatusTone.error,
  'not_taken' => StatusTone.warning,
  'moved' => StatusTone.info,
  _ => StatusTone.neutral,
};

/// Marks rows whose planned periods overlap another row of the same
/// employee.
List<VacationPlanLine> markConflicts(List<VacationPlanLine> lines) {
  bool overlaps(VacationPlanLine a, VacationPlanLine b) {
    final af = a.plannedStart, at = a.plannedEnd;
    final bf = b.plannedStart, bt = b.plannedEnd;
    if (af == null || at == null || bf == null || bt == null) return false;
    return af.compareTo(bt) <= 0 && bf.compareTo(at) <= 0;
  }

  return [
    for (var i = 0; i < lines.length; i++)
      VacationPlanLine(
        doc: lines[i].doc,
        docNumber: lines[i].docNumber,
        row: lines[i].row,
        factStart: lines[i].factStart,
        factDays: lines[i].factDays,
        state: lines[i].state,
        stateLabel: lines[i].stateLabel,
        conflict: [
          for (var j = 0; j < lines.length; j++)
            if (j != i &&
                lines[j].employee == lines[i].employee &&
                overlaps(lines[i], lines[j]))
              j,
        ].isNotEmpty,
      ),
  ];
}

typedef _PlanKey = ({String org, int year, String today});

/// The year's schedules, their rows with the actuals, and why the actuals are
/// missing: the rejection of the progress report (`null` if the report was
/// formed, or there is no schedule to request it for).
typedef VacationPlan = ({
  List<Document> docs,
  List<VacationPlanLine> lines,
  Object? progressError,
});

/// The schedules of the year (all divisions) with the facts; a change of
/// a document reloads them.
final vacationPlanProvider = FutureProvider.autoDispose
    .family<VacationPlan, _PlanKey>((ref, key) async {
      reloadOnChanges(ref, (c) => c.isDocument);
      final api = ref.watch(apiProvider);
      final page = await api.docList(
        org: key.org,
        types: const [HrCodes.vacationSchedule],
        where: {'year': KeyCond.eq(key.year)},
        limit: 50,
      );
      final docs = [
        for (final d in page.items)
          if (!d.deletionMark) await api.docGet(d.id),
      ];
      final facts = <(String, String), JsonMap>{};
      Object? progressError;
      if (docs.isNotEmpty) {
        try {
          final report = await api.reportRun(_progressReport, {
            'org': key.org,
            'year': key.year,
            'date': key.today,
          });
          for (final r in report.rows) {
            final c = r.cells;
            facts[(
                  c['name']?.toString() ?? '',
                  c['plannedStart']?.toString() ?? '',
                )] =
                c;
          }
        } on Object catch (e) {
          // Without the report the rows show only the plan, and the page says
          // why (a rejected report is never hidden).
          progressError = e;
        }
      }
      final lines = <VacationPlanLine>[
        for (final d in docs)
          for (final row in d.rows('rows'))
            () {
              final fact =
                  facts[(
                    row[r'employee$']?.toString() ?? '',
                    row['plannedStart']?.toString() ?? '',
                  )];
              final f = fact == null ? null : JsonReader(fact);
              return VacationPlanLine(
                doc: d.id!,
                docNumber: d.number ?? '',
                row: row,
                factStart: f?.optString('factStart'),
                factDays: f?.optInt('factDays'),
                state: f?.optString('state'),
                stateLabel: f?.stringOr('stateLabel', '') ?? '',
              );
            }(),
      ];
      return (
        docs: docs,
        lines: markConflicts(lines),
        progressError: progressError,
      );
    });

/// «Графік відпусток»: the rows of the year's schedules and a twelve-month
/// strip with the planned (outline) and taken (fill) vacations; overlaps are
/// red.
///
/// Keys: ↑↓; Enter opens the schedule document; Ins is «Оформити відпустку» for
/// the row; Ctrl+P prints the schedule; Ctrl+Shift+F5: оновити.
class VacationSchedulePage extends ConsumerStatefulWidget {
  const VacationSchedulePage({super.key, this.year});

  final int? year;

  @override
  ConsumerState<VacationSchedulePage> createState() =>
      _VacationSchedulePageState();
}

class _VacationSchedulePageState extends ConsumerState<VacationSchedulePage> {
  int? _year;
  int _selected = 0;

  /// The rows the table currently shows.
  List<VacationPlanLine> _lines = const [];

  /// The row under the cursor, read when an action runs, because a key pressed
  /// right after the cursor moves arrives before the rebuild.
  VacationPlanLine? get _current =>
      _lines.isEmpty ? null : _lines[_selected.clamp(0, _lines.length - 1)];

  @override
  void initState() {
    super.initState();
    _year = widget.year;
  }

  int _yearOf(String today) => _year ?? int.parse(today.substring(0, 4));

  void _refresh() => ref.invalidate(vacationPlanProvider);

  /// Opens the form of a new document [doc] at [location]; the schedule
  /// reloads when the form closes. The action ends when the form opens.
  void _open(String location, Document doc) => unawaited(
    context.push(location, extra: doc).then((_) {
      if (mounted) _refresh();
    }),
  );

  Future<String?> _print(PrintTarget target) async {
    await openPrintForm(context, ref.read(pdfOpenerProvider), target);
    return null;
  }

  Future<String?> _create(String org, int year) async {
    final api = ref.read(apiProvider);
    var doc = await api.docNew(
      HrCodes.vacationSchedule,
      org,
      date: ref.read(businessTodayProvider),
    );
    doc = doc.withHeaderValue('year', year);
    doc = await api.docCommand('hr.vacationSchedule.fill', doc);
    if (mounted) _open(AppRoutes.newDocument(HrCodes.vacationSchedule), doc);
    return null;
  }

  /// «Оформити відпустку» by the planned row.
  Future<String?> _vacation(String org, VacationPlanLine l) async {
    final api = ref.read(apiProvider);
    var doc = await api.docNew(
      HrCodes.vacation,
      org,
      date: ref.read(businessTodayProvider),
    );
    doc = doc.withHeaderValue('employee', l.employee, repr: l.name);
    if (l.kind case final k?) {
      doc = doc.withHeaderValue('vacationKind', k, repr: l.kindLabel);
    }
    if (l.plannedStart case final s?) {
      doc = doc.withHeaderValue('startDate', s);
    }
    if (l.plannedEnd case final e?) doc = doc.withHeaderValue('endDate', e);
    if (l.days case final d?) doc = doc.withHeaderValue('days', d);
    // The server derives what the values imply (no-local-doc-build).
    doc = await api.docRecalc(doc);
    if (mounted) _open(AppRoutes.newDocument(HrCodes.vacation), doc);
    return null;
  }

  /// The page's commands: Ins is «Оформити відпустку» for the row, F2 opens the
  /// schedule, Ctrl+P prints it, Ctrl+Shift+F5: оновити (the icon button on the
  /// bar).
  List<AppAction> _actions(
    String org,
    int year,
    VacationPlan? data,
    String? doc,
    VacationPlanLine? selected,
  ) {
    // «Створити графік» and «Оформити відпустку» create a document, so without
    // the «Створення» right for its type they are disabled with the server's
    // reason.
    final newSchedule = createDocumentPermit(ref, HrCodes.vacationSchedule);
    final newVacation = createDocumentPermit(ref, HrCodes.vacation);
    return [
      AppAction(
        id: 'refresh',
        label: 'Оновити',
        icon: Icons.refresh,
        shortcut: AppCommands.refresh,
        run: () async {
          _refresh();
          return null;
        },
      ),
      if (data != null && data.docs.isEmpty)
        AppAction(
          id: 'create',
          label: 'Створити графік на $year рік',
          icon: Icons.add,
          primary: true,
          enabled: newSchedule.isAllowed,
          disabledReason: newSchedule.reason,
          run: () => _create(org, year),
        ),
      if (doc != null) ...[
        AppAction(
          id: 'open',
          label: 'Відкрити графік',
          shortcut: AppCommands.open,
          run: () async {
            unawaited(context.push(AppRoutes.document(doc)));
            return null;
          },
        ),
        AppAction(
          id: 'vacation',
          label: 'Оформити відпустку',
          icon: Icons.beach_access_outlined,
          shortcut: AppCommands.create,
          primary: true,
          enabled: newVacation.isAllowed && selected != null,
          disabledReason: newVacation.reason ?? 'Оберіть рядок графіка',
          run: () => _vacation(org, _current!),
        ),
        AppAction(
          id: 'print',
          label: 'Друк графіка',
          icon: Icons.print_outlined,
          shortcut: AppCommands.print,
          run: () => _print(DocumentPrint(doc)),
        ),
        AppAction(
          id: 'notices',
          label: 'Друк повідомлень',
          run: () =>
              _print(DocumentPrint(doc, form: HrCodes.vacationNoticesForm)),
        ),
      ],
    ];
  }

  /// Whether an action is talking to the server (not a print, which has its own
  /// spinner in its button).
  static bool _actionRuns(BuildContext context) {
    final host = ActionHost.of(context);
    return host.busy && host.busyId != 'print' && host.busyId != 'notices';
  }

  @override
  Widget build(BuildContext context) {
    final org = ref.watch(activeOrgIdProvider);
    final today = ref.watch(businessTodayProvider);
    final year = _yearOf(today);
    if (org == null) {
      return const PageFrame(
        // Tab and Enter move through the fields, then to the buttons
        fieldsFirst: true,
        title: 'Графік відпусток',
        child: EmptyState(message: 'Оберіть організацію'),
      );
    }
    final value = ref.watch(
      vacationPlanProvider((org: org, year: year, today: today)),
    );
    final data = value.value;
    final lines = _lines = data?.lines ?? const <VacationPlanLine>[];
    final selected = lines.isEmpty
        ? null
        : lines[_selected.clamp(0, lines.length - 1)];
    final doc = selected?.doc ?? data?.docs.firstOrNull?.id;
    final conflicts = lines.where((l) => l.conflict).length;
    return ActionHost(
      actions: _actions(org, year, data, doc, selected),
      child: Builder(
        builder: (context) => PageFrame(
          // Tab and Enter move through the fields, then to the buttons
          fieldsFirst: true,
          title: 'Графік відпусток на $year рік',
          subtitle: data == null
              ? null
              : (data.docs.isEmpty
                    ? 'Графіка на $year рік ще немає'
                    : data.docs
                          .map((d) => '${d.number} (${d.status.label})')
                          .join(', ')),
          busy: _actionRuns(context) || value.isLoading,
          toolbar: _Toolbar(
            fields: [
              SizedBox(
                width: 120,
                child: FieldEditor(
                  key: const ValueKey('vacation-plan-year'),
                  meta: const FieldMeta(
                    name: 'year',
                    label: 'Рік',
                    kind: FieldKind.int_,
                    semantic: FieldSemantic.year,
                  ),
                  value: year,
                  onChanged: (v, _, {required commit}) {
                    final y = int.tryParse('${v ?? ''}');
                    if (commit && y != null && y > 1990 && y < 2100) {
                      setState(() => _year = y);
                    }
                  },
                ),
              ),
              if (conflicts > 0)
                StatusPill(
                  key: const Key('vacation-plan-conflicts'),
                  tone: StatusTone.error,
                  label: 'Перетини: $conflicts',
                ),
            ],
            trailing: [
              if (doc != null)
                const ActionButtons(
                  key: Key('vacation-plan-prints'),
                  only: ['print', 'notices'],
                ),
            ],
          ),
          actions: [
            // The icon is the target of the action «Оновити» (Ctrl+Shift+F5).
            ActionTarget(
              ids: const {'refresh'},
              child: ToolbarIconButton(
                key: const Key('vacation-plan-refresh'),
                tooltip: AppCommands.withKey(
                  context,
                  'Оновити',
                  AppCommands.refresh,
                ),
                icon: Icons.refresh,
                onPressed: _refresh,
              ),
            ),
            const ActionButtons(
              key: Key('vacation-plan-actions'),
              only: ['create', 'open', 'vacation'],
            ),
            const ActionMoreButton(),
          ],
          child: AsyncView(
            value: value,
            onRetry: _refresh,
            data: (d) => d.docs.isEmpty
                ? EmptyState(
                    icon: Icons.event_busy_outlined,
                    message:
                        'Графік відпусток на $year рік не складено. «Створити '
                        'графік» заповнить його працівниками з невикористаним '
                        'залишком і правом року.',
                  )
                : Padding(
                    padding: DsPage.body,
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        if (d.progressError case final e?) ...[
                          _ProgressError(error: e),
                          const SizedBox(height: DsSpace.sm),
                        ],
                        Expanded(
                          child: Card(
                            clipBehavior: Clip.antiAlias,
                            child: _table(context, org, year, d.lines),
                          ),
                        ),
                      ],
                    ),
                  ),
          ),
        ),
      ),
    );
  }

  Widget _table(
    BuildContext context,
    String org,
    int year,
    List<VacationPlanLine> lines,
  ) => DenseTable<VacationPlanLine>(
    key: const Key('vacation-plan-table'),
    autofocus: true,
    rows: lines,
    sortPrefsId: 'hr.vacationPlan',
    initialSelected: _selected,
    onSelectionChanged: (i, _) => setState(() => _selected = i),
    onActivate: (_, l) => unawaited(context.push(AppRoutes.document(l.doc))),
    columns: [
      GridColumn(id: 'name', label: 'Працівник', value: (l) => l.name, flex: 3),
      GridColumn(
        id: 'kindLabel',
        label: 'Вид',
        value: (l) => l.kindLabel,
        flex: 2,
      ),
      GridColumn(
        id: 'plannedStart',
        role: ColumnRole.date,
        label: 'З',
        value: (l) => Fmt.date(l.plannedStart),
      ),
      GridColumn(
        id: 'days',
        role: ColumnRole.amount,
        label: 'Днів',
        value: (l) => '${l.days ?? ''}',
      ),
      GridColumn(
        id: 'plannedEnd',
        role: ColumnRole.date,
        label: 'По',
        value: (l) => Fmt.date(l.plannedEnd),
      ),
      GridColumn(
        id: 'notifyBy',
        role: ColumnRole.code,
        label: 'Повідомити до',
        value: (l) => Fmt.date(l.notifyBy),
      ),
      GridColumn(
        id: 'notifiedOn',
        role: ColumnRole.code,
        label: 'Повідомлено',
        value: (l) => Fmt.date(l.notifiedOn),
      ),
      GridColumn(
        id: 'factStart',
        role: ColumnRole.code,
        label: 'Фактично',
        value: (l) => l.factStart == null
            ? ''
            : '${Fmt.date(l.factStart)}, ${l.factDays ?? ''} дн.',
      ),
      GridColumn(
        id: 'stateLabel',
        role: ColumnRole.code,
        label: 'Стан',
        value: (l) => l.conflict ? 'перетин' : l.stateLabel,
        builder: (context, l) => l.conflict
            ? const StatusPill(tone: StatusTone.error, label: 'перетин дат')
            : (l.stateLabel.isEmpty
                  ? const SizedBox.shrink()
                  : StatusPill(
                      tone: vacationStateTone(l.state),
                      label: l.stateLabel,
                    )),
      ),
      GridColumn(
        id: 'months',
        label: 'Січень … грудень: план — контур, факт — заливка',
        value: (l) => '',
        flex: 5,
        sortable: false,
        builder: (context, l) => SizedBox(
          height: double.infinity,
          child: YearStrip(
            key: ValueKey('vacation-strip-${l.employee}-${l.plannedStart}'),
            year: year,
            spans: l.spans,
          ),
        ),
      ),
    ],
  );
}

/// The year, the overlaps and the prints: one row with the prints on the
/// right; narrower than [DsBreakpoint.narrowTablet] they wrap.
class _Toolbar extends StatelessWidget {
  const _Toolbar({required this.fields, required this.trailing});

  final List<Widget> fields;
  final List<Widget> trailing;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) => DsBreakpoint.isNarrow(box.maxWidth)
        ? Wrap(
            spacing: DsSpace.lg,
            runSpacing: DsSpace.sm,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [...fields, ...trailing],
          )
        : Row(
            children: [
              for (final (i, c) in fields.indexed) ...[
                if (i > 0) const SizedBox(width: DsSpace.lg),
                c,
              ],
              const Spacer(),
              ...trailing,
            ],
          ),
  );
}

/// Why the rows show only the plan: the schedule progress report was rejected,
/// with its reason.
class _ProgressError extends StatelessWidget {
  const _ProgressError({required this.error});

  final Object error;

  @override
  Widget build(BuildContext context) => NoticeBanner(
    key: const Key('vacation-plan-progress-error'),
    tone: StatusTone.error,
    text:
        'Виконання графіка не сформовано — рядки показують лише план. '
        '${describeError(error)}',
    details: errorDetailsOf(error),
    diagnostics: errorDiagnosticsText(error),
    dense: true,
  );
}
