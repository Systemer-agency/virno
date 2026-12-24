import '../../../core/models/server_enums.g.dart';

import 'dart:math' as math;

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import '../../help/help_link.dart';
import '../localtax_api.dart';

/// The tone of a calendar obligation's state.
StatusTone localTaxTone(LocalTaxObligationStatus? status) => switch (status) {
  LocalTaxObligationStatus.done => StatusTone.success,
  LocalTaxObligationStatus.overdue => StatusTone.error,
  LocalTaxObligationStatus.due || null => StatusTone.warning,
};

IconData _statusIcon(LocalTaxObligationStatus? status) => switch (status) {
  LocalTaxObligationStatus.done => Icons.check_circle_outline,
  LocalTaxObligationStatus.overdue => Icons.error_outline,
  LocalTaxObligationStatus.due || null => Icons.schedule,
};

/// Month name of a deadline month `2026-03` («березень 2026»).
String dueMonthLabel(String month) => Period.tryParse(month)?.label ?? month;

/// The screen Enter opens for a calendar line: the declaration's package in
/// «Регламентована звітність» or a new payment to the budget.
String localTaxTarget(LocalTaxObligation o) => o.isDeclaration
    ? AppRoutes.regformsPage(module: 'localtax', form: o.form, period: o.period)
    : AppRoutes.newDocument('cash.bank_payment');

/// «Податковий календар місцевих податків»: the year's declaration and payment
/// deadlines with the accrued and paid amounts and the debt, by community. The
/// table fills the page; Enter opens the declaration's package or a new
/// payment.
class LocalTaxCalendarPage extends ConsumerWidget {
  const LocalTaxCalendarPage({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final org = ref.watch(activeOrganizationProvider);
    final period = ref.watch(workingPeriodProvider);
    return HelpTopicScope(
      topic: const PageHelpTopic('localtax', anchor: 'звіти'),
      child: PageFrame(
        title: 'Податковий календар місцевих податків',
        subtitle: '${org.value?.name ?? ''} • ${period.year} рік',
        actions: const [
          HelpTopicButton(
            topic: PageHelpTopic('localtax', anchor: 'звіти'),
            section: 'localtax',
          ),
        ],
        child: AsyncView(
          value: org,
          onRetry: () => ref.invalidate(organizationsProvider),
          data: (o) => o?.id == null
              ? const EmptyState(
                  icon: Icons.domain_disabled_outlined,
                  message: 'Немає організацій. Створіть організацію.',
                )
              : _CalendarBody(org: o!.id!, year: period.year),
        ),
      ),
    );
  }
}

class _CalendarBody extends ConsumerStatefulWidget {
  const _CalendarBody({required this.org, required this.year});

  final String org;
  final int year;

  @override
  ConsumerState<_CalendarBody> createState() => _CalendarBodyState();
}

class _CalendarBodyState extends ConsumerState<_CalendarBody> {
  LocalTaxObligation? _selected;

  @override
  Widget build(BuildContext context) {
    final key = (org: widget.org, year: widget.year);
    final calendar = ref.watch(localTaxCalendarProvider(key));
    return AsyncView<List<LocalTaxObligation>>(
      value: calendar,
      onRetry: () => ref.invalidate(localTaxCalendarProvider(key)),
      data: (rows) => _tableOverDetails(
        context: context,
        table: GridSheet(child: _table(rows)),
        details: _Details(obligation: _selected ?? rows.firstOrNull),
      ),
    );
  }

  Widget _table(
    List<LocalTaxObligation> rows,
  ) => DenseTable<LocalTaxObligation>(
    key: const Key('localtax-calendar'),
    rows: rows,
    autofocus: true,
    rowKey: (o) => o.key,
    sortPrefsId: 'localtax.calendar.get',
    emptyText: 'Немає об\'єктів оподаткування й розрахунків: строків у цьому році немає.',
    onSelectionChanged: (_, o) => setState(() => _selected = o),
    onActivate: (_, o) => context.go(localTaxTarget(o)),
    columns: [
      GridColumn(
        id: 'dueMonth',
        role: ColumnRole.date,
        label: 'Місяць',
        value: (o) => dueMonthLabel(o.dueMonth),
        sortValue: (o) => o.dueMonth,
      ),
      GridColumn(
        id: 'due',
        role: ColumnRole.date,
        label: 'Строк',
        value: (o) => Fmt.date(o.due),
        sortValue: (o) => o.due,
        tooltip: (o) => o.weekend
            ? 'За нормою ${Fmt.date(o.dueNominal)} — вихідний, строк переноситься'
            : o.dueNote,
      ),
      GridColumn(
        id: 'isDeclaration',
        role: ColumnRole.code,
        label: 'Що',
        value: (o) => o.isDeclaration ? 'Декларація' : 'Сплата',
      ),
      GridColumn(
        id: 'label',
        label: 'Зобов\'язання',
        value: (o) => o.label,
        flex: 4,
      ),
      GridColumn(
        id: 'accrued',
        role: ColumnRole.amount,
        label: 'Нараховано',
        value: (o) => o.isDeclaration ? '' : Fmt.amount(o.accrued),
      ),
      GridColumn(
        id: 'paid',
        role: ColumnRole.amount,
        label: 'Сплачено',
        value: (o) => o.isDeclaration ? '' : Fmt.amount(o.paid),
      ),
      GridColumn(
        id: 'balance',
        role: ColumnRole.amount,
        label: 'Борг',
        value: (o) => o.isDeclaration ? '' : Fmt.amount(o.balance),
      ),
      GridColumn(
        id: 'statusLabel',
        role: ColumnRole.status,
        label: 'Стан',
        value: (o) => o.statusLabel,
        builder: (context, o) => StatusBadge(
          tone: localTaxTone(o.status),
          icon: _statusIcon(o.status),
          label: o.statusLabel,
        ),
      ),
    ],
  );
}

/// The deadline norm of the selected line and the debt by community.
class _Details extends StatelessWidget {
  const _Details({required this.obligation});

  final LocalTaxObligation? obligation;

  @override
  Widget build(BuildContext context) {
    final o = obligation;
    if (o == null) return const SizedBox.shrink();
    final parts = o.communitiesText(Fmt.amount);
    return Padding(
      key: const Key('localtax-calendar-details'),
      padding: DsPage.body,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(o.dueNote, style: DsText.caption(context)),
          if (parts.isNotEmpty)
            Text('За громадами: $parts', style: DsText.caption(context)),
          Text(
            o.isDeclaration
                ? AppCommands.byInput(
                    context,
                    keys:
                        'Enter — відкрити пакет форми ${o.form} у '
                        '«Регламентованій звітності»',
                    touch:
                        'Торкніться рядка, щоб відкрити пакет форми '
                        '${o.form} у «Регламентованій звітності»',
                  )
                : AppCommands.byInput(
                    context,
                    keys:
                        'Enter — нова платіжна інструкція «Сплата податків і '
                        'зборів» (вкажіть податок і громаду)',
                    touch:
                        'Торкніться рядка, щоб створити платіжну інструкцію '
                        '«Сплата податків і зборів» (вкажіть податок і громаду)',
                  ),
            style: DsText.muted(context),
          ),
        ],
      ),
    );
  }
}

/// [table] above [details] (the selected row): the table takes the rest of the
/// page. In a phone-sized window, portrait or landscape (its shorter side is
/// narrower than [DsBreakpoint.phone]), the two scroll as one: the table keeps
/// the page height less a strip ([DsSize.tab]) for the finger to scroll by, but
/// at least [DsForm.tableMinHeight], and the details follow it. Otherwise, in
/// landscape the details would leave the table no rows.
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
