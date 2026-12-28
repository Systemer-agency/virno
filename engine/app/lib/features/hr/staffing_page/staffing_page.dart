import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/format/formatters.dart';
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
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/form_grid/form_body.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/split_pane/split_pane.dart';
import '../../../shell/routes.dart';
import '../hr_api.dart';
import '../hr_routes.dart';

typedef _VacancyKey = ({String org, String date});

/// The staffing on a date; a change of a document or of a catalog
/// reloads it.
final _vacanciesProvider = FutureProvider.autoDispose
    .family<Vacancies, _VacancyKey>((ref, key) {
      reloadOnChanges(ref, (c) => c.isDocument || c.isCatalog);
      return ref.watch(hrApiProvider).vacancies(org: key.org, date: key.date);
    });

/// A row of the staffing grid with the names resolved.
class StaffingLine {
  const StaffingLine(
    this.row, {
    required this.division,
    required this.position,
  });

  final VacancyRow row;
  final String division;
  final String position;

  bool get vacant => !row.outside && row.vacantUnits > 0;
  bool get over => !row.outside && row.vacantUnits < 0;
}

/// State of a position: tone and label of the column «Стан».
(StatusTone, String)? staffingState(StaffingLine l) {
  if (l.row.outside) return (StatusTone.info, 'Поза розписом');
  if (l.vacant) {
    return (StatusTone.warning, 'Вакансія ${Fmt.decimal(l.row.vacant)}');
  }
  if (l.over) return (StatusTone.error, 'Понад розпис');
  return null;
}

/// «Штатний розпис і розстановка»: the staffing table in force on a date,
/// divisions › positions with units, fund, occupied and vacant units (vacancies
/// highlighted), and the employees of the selected position below.
///
/// Keys: ↑↓ move through the positions; Ins is «Прийняти на вакансію»; Enter
/// goes to the position's employees, Enter there opens their personal file, Esc
/// goes back; Ctrl+Shift+F5: оновити.
class StaffingPage extends ConsumerStatefulWidget {
  const StaffingPage({super.key, this.date});

  /// `YYYY-MM-DD`; defaults to the server's working date.
  final String? date;

  @override
  ConsumerState<StaffingPage> createState() => _StaffingPageState();
}

class _StaffingPageState extends ConsumerState<StaffingPage> {
  String? _date;
  int _selected = 0;

  /// The positions the table currently shows.
  List<StaffingLine> _shown = const [];

  /// The position under the cursor, read when an action runs, because a key
  /// pressed right after the cursor moves arrives before the rebuild.
  StaffingLine? get _current =>
      _shown.isEmpty ? null : _shown[_selected.clamp(0, _shown.length - 1)];
  final _positionsFocus = FocusNode(debugLabel: 'staffing-positions');
  final _employeesFocus = FocusNode(debugLabel: 'staffing-employees');

  @override
  void initState() {
    super.initState();
    _date = widget.date;
  }

  @override
  void dispose() {
    _positionsFocus.dispose();
    _employeesFocus.dispose();
    super.dispose();
  }

  String get _effectiveDate => _date ?? ref.read(businessTodayProvider);

  void _refresh() => ref.invalidate(_vacanciesProvider);

  /// Opens the form of a new document [doc] at [location]; the staffing
  /// reloads when the form closes. The action ends when the form opens.
  void _open(String location, Document doc) => unawaited(
    context.push(location, extra: doc).then((_) {
      if (mounted) _refresh();
    }),
  );

  Future<String?> _hire(String org, StaffingLine line) async {
    final rate = line.row.hireRate;
    if (rate == null) return null;
    final date = _effectiveDate;
    final api = ref.read(apiProvider);
    var doc = await api.docNew(HrCodes.hire, org, date: date);
    doc = doc
        .withHeaderValue('startDate', date)
        .withHeaderValue('position', line.row.position, repr: line.position)
        .withHeaderValue('workRate', rate);
    if (line.row.division case final d?) {
      doc = doc.withHeaderValue('division', d, repr: line.division);
    }
    if (line.row.salary case final s? when hrNum(s) > 0) {
      doc = doc.withHeaderValue('salary', s);
    }
    // The server derives what the values imply (no-local-doc-build).
    doc = await api.docRecalc(doc);
    if (mounted) _open(AppRoutes.newDocument(HrCodes.hire), doc);
    return null;
  }

  /// «Змінити розпис»: a change to the schedule in force, entered on its basis;
  /// if there is none, a new full schedule.
  Future<String?> _changeSchedule(String org, StaffScheduleRef? current) async {
    final api = ref.read(apiProvider);
    final date = _effectiveDate;
    var doc = await api.docNew(
      HrCodes.staffSchedule,
      org,
      basedOn: current?.doc,
      date: date,
    );
    // The server derives what the values imply (no-local-doc-build).
    doc = await api.docRecalc(
      doc
          .withHeaderValue(
            'kind',
            (current == null
                    ? StaffScheduleKind.full
                    : StaffScheduleKind.change)
                .wire,
          )
          .withHeaderValue('effectiveDate', date),
    );
    if (mounted) {
      _open(
        AppRoutes.newDocument(HrCodes.staffSchedule, basedOn: current?.doc),
        doc,
      );
    }
    return null;
  }

  /// The title bar's commands; Ins is «Прийняти на вакансію», Ctrl+Shift+F5:
  /// оновити (the icon button on the bar).
  ///
  /// «Змінити розпис» and «Прийняти на вакансію» create a document, so without
  /// the «Створення» right for its type they are disabled with the server's
  /// reason.
  List<AppAction> _actions(String org, Vacancies? v, StaffingLine? selected) {
    final schedule = v?.schedule;
    final newSchedule = createDocumentPermit(ref, HrCodes.staffSchedule);
    final hire = createDocumentPermit(ref, HrCodes.hire);
    return [
      AppAction(
        id: 'refresh',
        label: 'Оновити',
        icon: DsIcons.refresh,
        shortcut: AppCommands.refresh,
        run: () async {
          _refresh();
          return null;
        },
      ),
      if (schedule != null)
        AppAction(
          id: 'openSchedule',
          label: 'Відкрити ${schedule.number}',
          run: () async {
            unawaited(context.push(AppRoutes.document(schedule.doc)));
            return null;
          },
        ),
      AppAction(
        id: 'changeSchedule',
        label: schedule == null ? 'Створити розпис' : 'Змінити розпис',
        enabled: newSchedule.isAllowed && v != null,
        disabledReason: newSchedule.reason,
        run: () => _changeSchedule(org, schedule),
      ),
      AppAction(
        id: 'hr.hire',
        label: 'Прийняти на вакансію',
        icon: DsIcons.personAdd,
        shortcut: AppCommands.create,
        primary: true,
        enabled: hire.isAllowed && selected?.row.hireRate != null,
        disabledReason:
            hire.reason ??
            (selected == null
                ? 'Оберіть посаду'
                : 'На посаді «${selected.position}» немає вакантних одиниць'),
        run: () => _hire(org, _current!),
      ),
    ];
  }

  List<StaffingLine> _lines(Vacancies v) {
    final lines = [
      for (final r in v.rows)
        StaffingLine(
          r,
          division: r.division == null
              ? 'Без підрозділу'
              : (r.divisionName ?? r.division!),
          position: r.positionName ?? r.position,
        ),
    ];
    lines.sort((a, b) {
      final d = compareUk(a.division, b.division);
      return d != 0 ? d : compareUk(a.position, b.position);
    });
    return lines;
  }

  @override
  Widget build(BuildContext context) {
    final org = ref.watch(activeOrgIdProvider);
    final today = ref.watch(businessTodayProvider);
    final date = _date ?? today;
    if (org == null) {
      return const PageFrame(
        // Tab and Enter move through the fields, then to the buttons
        fieldsFirst: true,
        title: 'Штатний розпис і розстановка',
        child: EmptyState(message: 'Оберіть організацію'),
      );
    }
    final value = ref.watch(_vacanciesProvider((org: org, date: date)));
    final v = value.value;
    final lines = v == null ? null : _lines(v);
    _shown = lines ?? const [];
    final selected = lines == null || lines.isEmpty
        ? null
        : lines[_selected.clamp(0, lines.length - 1)];
    final schedule = v?.schedule;
    return ActionHost(
      actions: _actions(org, v, selected),
      child: Builder(
        builder: (context) => PageFrame(
          // Tab and Enter move through the fields, then to the buttons
          fieldsFirst: true,
          title: 'Штатний розпис і розстановка',
          subtitle: v == null
              ? null
              : (schedule == null
                    ? 'Штатного розпису на ${Fmt.date(date)} немає: показано '
                          'посади працівників'
                    : 'Чинний розпис ${schedule.number} з '
                          '${Fmt.date(schedule.effectiveDate)}'),
          busy: _actionRuns(context) || value.isLoading,
          toolbar: Row(
            children: [
              SizedBox(
                width: 170,
                child: FieldEditor(
                  key: const ValueKey('staffing-date'),
                  meta: const FieldMeta(
                    name: 'date',
                    label: 'На дату',
                    kind: FieldKind.date,
                  ),
                  value: date,
                  onChanged: (v, _, {required commit}) {
                    if (v != null && commit) setState(() => _date = '$v');
                  },
                ),
              ),
            ],
          ),
          actions: [
            // The icon is the target of the action «Оновити» (Ctrl+Shift+F5).
            ActionTarget(
              ids: const {'refresh'},
              child: ToolbarIconButton(
                key: const Key('staffing-refresh'),
                tooltip: AppCommands.withKey(
                  context,
                  'Оновити',
                  AppCommands.refresh,
                ),
                icon: DsIcons.refresh,
                onPressed: _refresh,
              ),
            ),
            const ActionButtons(
              only: ['openSchedule', 'changeSchedule', 'hr.hire'],
            ),
            const ActionMoreButton(),
          ],
          child: AsyncView<Vacancies>(
            value: value,
            onRetry: _refresh,
            data: (v) => lines == null
                ? const LoadingIndicator()
                : _body(context, org, v, lines, selected),
          ),
        ),
      ),
    );
  }

  /// Whether an action of the page is talking to the server.
  static bool _actionRuns(BuildContext context) => ActionHost.of(context).busy;

  Widget _body(
    BuildContext context,
    String org,
    Vacancies v,
    List<StaffingLine> lines,
    StaffingLine? selected,
  ) {
    final t = v.totals;
    final totals = [
      Text('Штатних одиниць: ${Fmt.decimal(t.units)}'),
      Text('Зайнято: ${Fmt.decimal(t.occupied)}'),
      Text('Тимчасово відсутні: ${Fmt.decimal(t.temporarilyAbsent)}'),
      Text('Вакантно: ${Fmt.decimal(t.vacant)}'),
      Text('Фонд: ${Fmt.amount(t.monthlyFund)}'),
    ];
    // On a phone, a one-line footer cuts each of the five totals to «Штатн…»; a
    // narrow tablet or a phone on its side would put them past the right edge
    // of a table wider than the window. There the totals go under the table, as
    // wide as the page in either layout of the rows, wrapped into lines.
    final window = MediaQuery.sizeOf(context);
    final wrapTotals =
        DsBreakpoint.isNarrow(window.width) ||
        DsBreakpoint.isCompactWindow(window);
    final positions = DenseTable<StaffingLine>(
      key: const Key('staffing-table'),
      focusNode: _positionsFocus,
      autofocus: true,
      rows: lines,
      sortPrefsId: 'hr.staffing',
      initialSelected: _selected.clamp(0, lines.isEmpty ? 0 : lines.length - 1),
      emptyText: 'Немає посад: проведіть штатний розпис або прийняття',
      onSelectionChanged: (i, _) => setState(() => _selected = i),
      onActivate: (i, _) {
        setState(() => _selected = i);
        _employeesFocus.requestFocus();
      },
      rowTextStyle: (context, l) => l.vacant ? DsText.strong(context) : null,
      columns: [
        GridColumn(
          id: 'division',
          label: 'Підрозділ',
          value: (l) => l.division,
          flex: 2,
        ),
        GridColumn(
          id: 'position',
          label: 'Посада',
          value: (l) => l.position,
          flex: 3,
        ),
        GridColumn(
          id: 'classifierCode',
          role: ColumnRole.code,
          label: 'Код КП',
          value: (l) => l.row.classifierCode ?? '',
        ),
        GridColumn(
          id: 'units',
          role: ColumnRole.amount,
          label: 'Одиниць',
          value: (l) => Fmt.decimal(l.row.units),
        ),
        GridColumn(
          id: 'salary',
          role: ColumnRole.amount,
          label: 'Оклад',
          value: (l) => Fmt.amount(l.row.salary),
        ),
        GridColumn(
          id: 'monthlyFund',
          role: ColumnRole.amount,
          label: 'Фонд на місяць',
          value: (l) => Fmt.amount(l.row.monthlyFund),
        ),
        GridColumn(
          id: 'occupied',
          role: ColumnRole.amount,
          label: 'Зайнято',
          value: (l) => Fmt.decimal(l.row.occupied),
        ),
        GridColumn(
          id: 'temporarilyAbsent',
          role: ColumnRole.amount,
          label: 'Відсутні',
          value: (l) => Fmt.decimal(l.row.temporarilyAbsent),
        ),
        GridColumn(
          id: 'outside',
          role: ColumnRole.amount,
          label: 'Вакантно',
          value: (l) => l.row.outside ? '' : Fmt.decimal(l.row.vacant),
        ),
        GridColumn(
          id: 'state',
          role: ColumnRole.code,
          label: 'Стан',
          value: (l) => staffingState(l)?.$2 ?? '',
          builder: (context, l) => switch (staffingState(l)) {
            (final tone, final label) => StatusPill(
              key: ValueKey('staffing-state-${l.row.position}'),
              tone: tone,
              label: label,
            ),
            null => const SizedBox.shrink(),
          },
        ),
      ],
      footer: wrapTotals
          ? null
          : GridFooter(key: const Key('staffing-totals'), children: totals),
    );
    final people = selected?.row.employees ?? const <VacancyEmployee>[];
    final employees = CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): () =>
            _positionsFocus.requestFocus(),
      },
      child: DenseTable<VacancyEmployee>(
        semanticsId: 'hr.staffing.employees',
        key: ValueKey('staffing-employees-${selected?.row.position}'),
        focusNode: _employeesFocus,
        rows: people,
        emptyText: selected == null
            ? 'Оберіть посаду'
            : 'На посаді «${selected.position}» нікого немає',
        // Opens over the staff list, so «←» in «Особова справа» comes back
        // here.
        onActivate: (_, e) => unawaited(
          context.push<Object?>(HrRoutes.personalFile(employee: e.employee)),
        ),
        columns: [
          GridColumn(
            id: 'tabNumber',
            role: ColumnRole.code,
            label: 'Таб. №',
            value: (e) => e.tabNumber,
          ),
          GridColumn(
            id: 'name',
            label: 'Працівник',
            value: (e) => e.name,
            flex: 3,
          ),
          GridColumn(
            id: 'rate',
            role: ColumnRole.amount,
            label: 'Ставка',
            value: (e) => Fmt.decimal(e.rate),
          ),
          GridColumn(
            id: 'salary',
            role: ColumnRole.amount,
            label: 'Оклад',
            value: (e) => Fmt.amount(e.salary),
          ),
          GridColumn(
            id: 'employment',
            role: ColumnRole.code,
            label: 'Зайнятість',
            value: (e) => e.employment?.shortLabel ?? '',
          ),
          GridColumn(
            id: 'since',
            role: ColumnRole.code,
            label: 'Працює з',
            value: (e) => Fmt.date(e.since),
          ),
          GridColumn(
            id: 'replaced',
            label: 'Примітка',
            value: (e) => [
              if (e.absent) 'тимчасово відсутній',
              if (e.replaced) 'є заміна',
            ].join(', '),
            flex: 2,
          ),
        ],
      ),
    );
    final positionsCard = GridSheet(
      margin: _positionsMargin,
      child: wrapTotals
          ? Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Expanded(child: positions),
                _WrappedTotals(totals),
              ],
            )
          : positions,
    );
    final employeesCard = GridSheet(margin: _employeesMargin, child: employees);
    final employeesHeader = Padding(
      padding: DsPage.toolbar,
      child: SectionTitle.minor(
        selected == null
            ? 'Працівники посади'
            : 'Працівники: ${selected.division} › ${selected.position}',
      ),
    );
    final grid = DsGridSize.of(context);
    final minPositions = math.max(
      _minPositions,
      grid.heightFor(_rowsInSight) + _positionsMargin.vertical,
    );
    final minEmployees =
        grid.heightFor(_rowsInSight) + _employeesMargin.vertical;
    return LayoutBuilder(
      builder: (context, box) {
        // On a phone on its side the pane is too low for both tables, and the
        // divider would collapse the employees to their header for good. Both
        // then go into one scroll, each in a box as tall as the scroll less a
        // strip (`FormBody.flowGrip`) for the finger to scroll the page by, and
        // never lower than its table with [_rowsInSight] rows. Wrapped totals
        // stand under the box of the positions, not inside it.
        if (box.maxHeight <
            minPositions + minEmployees + SplitPane.dividerSize) {
          double height(EdgeInsets margin) => math.max(
            grid.heightFor(_rowsInSight) + margin.vertical,
            box.maxHeight - FormBody.flowGrip,
          );
          return ListView(
            key: const Key('staffing-flow'),
            children: [
              Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  SizedBox(
                    height: height(_positionsMargin),
                    child: GridSheet(
                      margin: _positionsMargin,
                      child: positions,
                    ),
                  ),
                  if (wrapTotals)
                    Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: DsPage.gutter,
                      ),
                      child: _WrappedTotals(totals),
                    ),
                ],
              ),
              employeesHeader,
              SizedBox(height: height(_employeesMargin), child: employeesCard),
            ],
          );
        }
        return SplitPane(
          id: 'hr.staffing',
          minFirst: minPositions,
          minSecond: minEmployees,
          first: positionsCard,
          second: employeesCard,
          secondHeader: employeesHeader,
        );
      },
    );
  }

  /// The sheets keep the gutter of the page; the divider and the title of the
  /// employees have their own gaps.
  static const _positionsMargin = EdgeInsets.fromLTRB(
    DsPage.gutter,
    DsSpace.md,
    DsPage.gutter,
    DsSpace.xs,
  );
  static const _employeesMargin = EdgeInsets.fromLTRB(
    DsPage.gutter,
    DsSpace.xs,
    DsPage.gutter,
    DsPage.gutter,
  );

  /// The minimum heights of the divider's panes: the positions keep a few rows
  /// (and never less than [_minPositions]), and each table its header and
  /// [_rowsInSight] rows. A pane lower than both has no room for the divider.
  static const _minPositions = 160.0;
  static const _rowsInSight = 3;
}

/// The staffing totals under the table in a narrow window: styled like a grid
/// footer (`GridStyle`), and wrapped into as many lines as the width needs
/// instead of one line that cuts them off.
class _WrappedTotals extends StatelessWidget {
  const _WrappedTotals(this.totals);

  final List<Widget> totals;

  @override
  Widget build(BuildContext context) {
    final style = GridStyle.of(context);
    return Container(
      key: const Key('staffing-totals'),
      decoration: style.footerDecoration,
      foregroundDecoration: style.footerForeground(),
      padding: DsGrid.cellPadding,
      child: DefaultTextStyle.merge(
        style: style.totalText,
        child: Wrap(
          alignment: WrapAlignment.end,
          spacing: DsSpace.xl,
          runSpacing: DsSpace.xxs,
          children: totals,
        ),
      ),
    );
  }
}

/// The kind of employment in the narrow column «Зайнятість» of the staffing
/// table: the server's names ([EmploymentType.label]) are for a field.
extension EmploymentShortLabel on EmploymentType {
  String get shortLabel => switch (this) {
    EmploymentType.main => 'Основне місце',
    EmploymentType.internalCombo ||
    EmploymentType.externalCombo => 'Сумісництво',
    EmploymentType.gph => 'ЦПД',
    EmploymentType.gig => 'Гіг-спеціаліст',
  };
}
