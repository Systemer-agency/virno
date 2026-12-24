import 'dart:math' as math;

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import '../../help/help_link.dart';
import '../regforms_calendar.dart';
import '../regforms_filing.dart';
import '../regforms_filing_strip/regforms_filing_strip.dart';

IconData _stateIcon(RegformCalendarState state) => switch (state) {
  RegformCalendarState.filed ||
  RegformCalendarState.paid => Icons.check_circle_outline,
  RegformCalendarState.overdue => Icons.error_outline,
  RegformCalendarState.notFiled => Icons.remove_circle_outline,
  RegformCalendarState.exported => Icons.upload_file_outlined,
  RegformCalendarState.notExported ||
  RegformCalendarState.expected => Icons.schedule,
};

/// The screen that Enter opens on a line: the report's package in
/// «Регламентована звітність», or for a tax, the package of the form that
/// declares it (the sum to pay is the sum in the return).
String regCalendarTarget(RegCalendarLine l) =>
    AppRoutes.regformsPage(form: l.form, period: l.period);

/// «Календар звітності» in «Звітність»: the reports to file and the taxes to
/// pay this month and next, and whatever is overdue (an unfiled report, for the
/// number of months set in the program, 3 by default), with their deadlines,
/// states and sums. The table fills the page; Enter opens the package of the
/// line's form (for a tax, the return that declares it); Ctrl+Enter marks the
/// report as filed (or removes the mark).
class RegformsCalendarPage extends ConsumerWidget {
  const RegformsCalendarPage({super.key});

  static const _help = PageHelpTopic('regforms', anchor: 'calendar');

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final org = ref.watch(activeOrganizationProvider);
    return HelpTopicScope(
      topic: _help,
      child: PageFrame(
        title: 'Календар звітності',
        subtitle:
            '${org.value?.name ?? ''} • строки звітів і податків цього й '
            'наступного місяця і прострочене',
        actions: const [HelpTopicButton(topic: _help, section: 'reporting')],
        child: AsyncView(
          value: org,
          onRetry: () => ref.invalidate(organizationsProvider),
          data: (o) => o?.id == null
              ? const EmptyState(
                  icon: Icons.domain_disabled_outlined,
                  message: 'Немає організацій. Створіть організацію.',
                )
              : _CalendarBody(org: o!.id!),
        ),
      ),
    );
  }
}

class _CalendarBody extends ConsumerStatefulWidget {
  const _CalendarBody({required this.org});

  final String org;

  @override
  ConsumerState<_CalendarBody> createState() => _CalendarBodyState();
}

class _CalendarBodyState extends ConsumerState<_CalendarBody> {
  RegCalendarLine? _selected;

  RegCalendarApi get _api => ref.read(regCalendarApiProvider);

  void _refresh() => ref.invalidate(regCalendarProvider(widget.org));

  /// Finds line [l] among the newly read rows (the same report after a reload).
  RegCalendarLine? _current(List<RegCalendarLine> rows, RegCalendarLine? l) =>
      l == null
      ? rows.firstOrNull
      : rows.where((r) => r.key == l.key).firstOrNull;

  List<AppAction> _actions(RegCalendarLine? l) {
    final report = l != null && l.isReport;
    final marked = l?.marked ?? false;
    return [
      AppAction(
        id: 'calendar-filed',
        label: marked ? 'Зняти позначку «подано»' : 'Позначити поданим',
        icon: marked ? Icons.undo : Icons.task_alt,
        shortcut: AppCommands.submit,
        primary: true,
        enabled:
            report &&
            !l.filedElsewhere &&
            (marked || l.state != RegformCalendarState.notFiled),
        disabledReason: !report
            ? 'Виберіть звіт'
            : l.filedElsewhere
            ? 'Звіт подано: ${l.filing?.filedBy?.text ?? 'журнал подань'}'
            : 'Форму вимкнено для організації',
        // A marked overdue row from a past month leaves the calendar, so one
        // Ctrl+Enter must not hide it silently: the confirmation says where the
        // mark can be removed.
        confirm: report && !marked && l.state == RegformCalendarState.overdue
            ? '«${l.title}» за ${l.periodLabel} (строк '
                  '${Fmt.date(l.due)}) буде позначено поданим, і рядок '
                  'зникне з календаря. Зняти позначку можна в '
                  '«Регламентованій звітності» — «Стан подання» цього звіту.'
            : null,
        run: () async {
          // Removing the mark asks for confirmation first, as the «Стан
          // подання» strip does.
          if (marked && !await confirmFilingUnmark(context, form: l!.form)) {
            return null;
          }
          if (!mounted) return null;
          await _api.setFilingMark(widget.org, l!, filed: !marked);
          if (!mounted) return null;
          _refresh();
          return marked
              ? 'Позначку «подано» знято: ${l.title}, ${l.periodLabel}'
              : 'Позначено поданим: ${l.title}, ${l.periodLabel}';
        },
      ),
      AppAction(
        id: 'calendar-form-off',
        label: l?.state == RegformCalendarState.notFiled
            ? 'Подаємо цю форму'
            : 'Не подаємо цю форму',
        icon: Icons.block,
        enabled: report && l.switchable,
        disabledReason: report
            ? 'Форму ДПС організація подає за своїм профілем'
            : 'Виберіть форму Держстату',
        hint:
            'Форму Держстату подає лише респондент обстеження: якщо '
            'організації немає в переліку, вимкніть форму',
        run: () async {
          final on = l!.state == RegformCalendarState.notFiled;
          await _api.setFormFiled(widget.org, l.form, files: on);
          if (!mounted) return null;
          _refresh();
          return on
              ? 'Форму ${l.form} знову подаємо'
              : 'Форму ${l.form} не подаємо: її строки не на панелі';
        },
      ),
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
    ];
  }

  @override
  Widget build(BuildContext context) {
    final calendar = ref.watch(regCalendarProvider(widget.org));
    return AsyncView<List<RegCalendarLine>>(
      value: calendar,
      onRetry: _refresh,
      data: (rows) {
        final selected = _current(rows, _selected);
        final overdue = rows
            .where((r) => r.state == RegformCalendarState.overdue)
            .length;
        return ActionHost(
          actions: _actions(selected),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: DsPage.body,
                child: Wrap(
                  spacing: DsSpace.md,
                  runSpacing: DsSpace.md,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    StatusPill(
                      key: const Key('calendar-overdue'),
                      tone: overdue > 0 ? StatusTone.error : StatusTone.neutral,
                      label: 'Прострочено: $overdue',
                    ),
                    const ActionButtons(),
                  ],
                ),
              ),
              Expanded(
                child: _tableOverDetails(
                  context: context,
                  table: GridSheet(
                    margin: GridSheet.underToolbar,
                    child: _table(rows),
                  ),
                  details: _Details(line: selected),
                ),
              ),
            ],
          ),
        );
      },
    );
  }

  Widget _table(List<RegCalendarLine> rows) => DenseTable<RegCalendarLine>(
    key: const Key('regforms-calendar'),
    rows: rows,
    autofocus: true,
    rowKey: (l) => l.key,
    sortPrefsId: 'regforms.calendar.list',
    emptyText:
        'Цього й наступного місяця строків подання звітів і сплати '
        'податків немає, прострочених теж',
    onSelectionChanged: (_, l) => setState(() => _selected = l),
    onActivate: (_, l) => context.go(regCalendarTarget(l)),
    columns: [
      GridColumn(
        id: 'due',
        role: ColumnRole.date,
        label: 'Строк',
        value: (l) => Fmt.date(l.due),
        sortValue: (l) => l.due,
        tooltip: (l) => l.note ?? '',
      ),
      GridColumn(
        id: 'isReport',
        role: ColumnRole.code,
        label: 'Що',
        value: (l) => l.isReport ? 'Подати' : 'Сплатити',
      ),
      GridColumn(
        id: 'title',
        label: 'Звіт або податок',
        value: (l) => l.isReport ? '${l.form} ${l.title}' : l.title,
        flex: 4,
      ),
      GridColumn(
        id: 'periodLabel',
        role: ColumnRole.date,
        label: 'Період',
        value: (l) => l.periodLabel,
        sortValue: (l) => l.period,
      ),
      GridColumn(
        id: 'accrued',
        role: ColumnRole.amount,
        label: 'Нараховано',
        value: (l) => l.accrued == null ? '' : Fmt.amount(l.accrued),
      ),
      GridColumn(
        id: 'paid',
        role: ColumnRole.amount,
        label: 'Сплачено',
        value: (l) => l.paid == null ? '' : Fmt.amount(l.paid),
      ),
      GridColumn(
        id: 'balance',
        role: ColumnRole.amount,
        label: 'До сплати',
        value: (l) => l.balance == null ? '' : Fmt.amount(l.balance),
      ),
      GridColumn(
        id: 'stateLabel',
        role: ColumnRole.status,
        label: 'Стан',
        value: (l) => l.stateLabel,
        builder: (context, l) => StatusBadge(
          tone: l.state.tone,
          icon: _stateIcon(l.state),
          label: l.stateLabel,
        ),
      ),
    ],
  );
}

/// How the last day of the selected line is counted and what Enter does.
class _Details extends StatelessWidget {
  const _Details({required this.line});

  final RegCalendarLine? line;

  @override
  Widget build(BuildContext context) {
    final l = line;
    if (l == null) return const SizedBox.shrink();
    final f = l.filing;
    final facts = [
      if (f?.exportedOn case final d?) 'XML вивантажено ${Fmt.date(d)}',
      if (f != null && f.isFiled)
        [
          'подано',
          if (f.filedOn case final d?) Fmt.date(d),
          if (f.receipt case final r? when r.isNotEmpty) 'квитанція № $r',
          if (f.filedBy case final o?) o.text,
        ].join(', '),
    ];
    return Padding(
      key: const Key('regforms-calendar-details'),
      padding: DsPage.body,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          if (l.note != null) Text(l.note!, style: DsText.caption(context)),
          if (facts.isNotEmpty)
            Text(facts.join('; '), style: DsText.caption(context)),
          Text(
            l.isReport
                ? AppCommands.byInput(
                    context,
                    keys:
                        'Enter — відкрити пакет форми ${l.form} у '
                        '«Регламентованій звітності»; Ctrl+Enter — позначити '
                        'поданим або зняти позначку',
                    touch:
                        'Торкніться рядка, щоб відкрити пакет форми '
                        '${l.form} у «Регламентованій звітності»',
                  )
                : AppCommands.byInput(
                    context,
                    keys:
                        'Enter — відкрити пакет форми ${l.form}, якою '
                        'задекларовано податок; сплату вносять платіжною '
                        'інструкцією в розділі «Банк і каса»',
                    touch:
                        'Торкніться рядка, щоб відкрити пакет форми '
                        '${l.form}, якою задекларовано податок',
                  ),
            style: DsText.muted(context),
          ),
        ],
      ),
    );
  }
}

/// [table] above [details]: the table takes the rest of the page; in a
/// phone-sized window the two scroll as one (as in the local tax calendar).
Widget _tableOverDetails({
  required BuildContext context,
  required Widget table,
  required Widget details,
}) {
  if (!DsBreakpoint.isPhone(MediaQuery.sizeOf(context).shortestSide)) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(child: table),
        details,
      ],
    );
  }
  return LayoutBuilder(
    builder: (context, box) => SingleChildScrollView(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SizedBox(
            height: math.max(DsForm.tableMinHeight, box.maxHeight - DsSize.tab),
            child: table,
          ),
          details,
        ],
      ),
    ),
  );
}
