import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/models/models.dart';
import '../../../core/rpc/rpc_client.dart';
import '../../../core/server_permits.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import '../../documents/document_status.dart';
import '../../reports/embedded_report.dart';
import '../payroll_api.dart';

/// Tabs of the payroll section (`/payroll?tab=…`).
enum PayrollTab {
  sheet('Розрахункова відомість'),
  payslips('Розрахункові листки'),
  tax('Звіт з ПДФО, ВЗ і ЄСВ');

  const PayrollTab(this.label);

  final String label;

  static PayrollTab parse(String? wire) =>
      PayrollTab.values.where((t) => t.name == wire).firstOrNull ?? sheet;
}

/// «Зарплата»: monthly calculation (opens the `payroll.accrual` draft), the
/// payroll sheet, payslips per employee and the tax report.
///
/// The month is the working period: «Зарплату не нараховано» opens its oldest
/// month (`/payroll?period=2026-01`, which the shell takes as the working
/// period, shell/month_of_address.dart).
///
/// Keys: Ctrl+Enter calculates payroll for the working period.
class PayrollPage extends ConsumerStatefulWidget {
  const PayrollPage({super.key, this.initialTab = PayrollTab.sheet});

  final PayrollTab initialTab;

  @override
  ConsumerState<PayrollPage> createState() => _PayrollPageState();
}

class _PayrollPageState extends ConsumerState<PayrollPage> {
  /// «Створення» of the hire order, as the last build read it: the snack
  /// about employees without a hire offers it only with the right.
  Permit _hire = Permit.allowed;

  void _refresh(PayrollKey key) {
    ref
      ..invalidate(payrollAccrualsProvider(key))
      ..invalidate(payrollReportProvider)
      ..invalidate(payslipProvider);
  }

  /// «Розрахувати»: the question when the period already has accruals,
  /// then `payroll.preview` and the form of the draft.
  Future<String?> _calculate(String org, Period period) async {
    final key = (org: org, period: period);
    List<DocListItem> existing;
    try {
      existing = await ref.read(payrollAccrualsProvider(key).future);
    } on Object {
      existing = const [];
    }
    if (!mounted) return null;
    if (existing.isNotEmpty && !await _confirmRecalculation(period, existing)) {
      return null;
    }
    if (!mounted) return null;
    Document doc;
    try {
      doc = await ref.read(payrollApiProvider).preview(org, period);
    } on RpcException catch (e) {
      if (e.kind != notHiredKind || !mounted) rethrow;
      // Employees without a hire (cards of the setup wizard): the message
      // names them, the action opens the hire order.
      showSnack(
        context,
        errorSnackText(e),
        tone: StatusTone.error,
        action: _hire.isAllowed
            ? SnackAction(
                'Прийняття на роботу',
                () => unawaited(context.push(AppRoutes.newDocument(hireDoc))),
              )
            : null,
      );
      return null;
    }
    if (!mounted) return null;
    final location = doc.isNew
        ? AppRoutes.newDocument(doc.type)
        : AppRoutes.document(doc.id!);
    // The action ends here: the page of the draft is the user's.
    unawaited(
      context.push(location, extra: doc).then((_) {
        if (mounted) _refresh(key);
      }),
    );
    return null;
  }

  Future<bool> _confirmRecalculation(
    Period period,
    List<DocListItem> existing,
  ) {
    return showConfirmDialog(
      context,
      key: const Key('payroll-recalc-dialog'),
      title: 'Розрахувати зарплату ще раз?',
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('За ${period.label.toLowerCase()} уже є нарахування:'),
          const SizedBox(height: DsSpace.xs),
          for (final d in existing)
            Text('• ${d.number} від ${Fmt.date(d.date)} — ${d.status.label}'),
          const SizedBox(height: DsSpace.md),
          const Text(
            'Документ буде заповнено заново: рядки, введені вручну, '
            'лишаються, а проведений документ перепроводиться, коли ви '
            'його запишете. Те саме робить команда «Заповнити» у формі '
            'нарахування.',
          ),
        ],
      ),
      confirmLabel: 'Розрахувати',
      confirmKey: const Key('payroll-recalc-confirm'),
    );
  }

  @override
  Widget build(BuildContext context) {
    final org = ref.watch(activeOrganizationProvider);
    final period = ref.watch(workingPeriodProvider);
    final orgId = org.value?.id;
    _hire = createDocumentPermit(ref, hireDoc);
    return AppTabController(
      length: PayrollTab.values.length,
      initialIndex: widget.initialTab.index,
      child: ActionHost(
        actions: [
          AppAction(
            id: 'accrualJournal',
            label: 'Журнал нарахувань',
            run: () async {
              context.go(AppRoutes.documentJournal(type: payrollAccrualType));
              return null;
            },
          ),
          AppAction(
            id: 'employees',
            label: 'Працівники',
            run: () async {
              context.go(AppRoutes.catalog(employeeCatalog));
              return null;
            },
          ),
          AppAction(
            id: 'calculate',
            label: 'Розрахувати за ${period.label.toLowerCase()}',
            icon: DsIcons.calculator,
            shortcut: AppCommands.submit,
            primary: true,
            enabled: orgId != null,
            run: () => _calculate(orgId!, period),
          ),
        ],
        child: Focus(
          autofocus: true,
          child: PageFrame(
            title: 'Зарплата',
            subtitle: '${org.value?.name ?? ''} • ${period.label}',
            actions: const [ActionButtons()],
            child: AsyncView(
              value: org,
              onRetry: () => ref.invalidate(organizationsProvider),
              data: (o) => o?.id == null
                  ? const EmptyState(
                      icon: DsIcons.companyOff,
                      message: 'Немає організацій. Створіть організацію в довідниках.',
                    )
                  : _body(context, o!.id!, period),
            ),
          ),
        ),
      ),
    );
  }

  Widget _body(BuildContext context, String org, Period period) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const _ActionBusyBar(),
        _AccrualsStrip(org: org, period: period),
        AppTabBar.page(
          tabs: [
            for (final t in PayrollTab.values)
              AppTab(t.label, key: Key('payroll-tab-${t.name}')),
          ],
        ),
        Expanded(
          child: AppTabView(
            children: [
              _PeriodReport(
                org: org,
                period: period,
                code: PayrollReports.sheet,
              ),
              _PayslipsView(org: org, period: period),
              _PeriodReport(
                org: org,
                period: period,
                code: PayrollReports.taxReport,
              ),
            ],
          ),
        ),
      ],
    );
  }
}

/// The bar under the title while «Розрахувати» is talking to the server (not
/// while it is asking a question).
class _ActionBusyBar extends StatelessWidget {
  const _ActionBusyBar();

  @override
  Widget build(BuildContext context) {
    final host = ActionHost.of(context);
    return ValueListenableBuilder<int>(
      valueListenable: DialogHost.openCount,
      builder: (context, _, _) =>
          BusyBar(busy: host.busy && !host.waitsForDialog),
    );
  }
}

/// Payroll accrual documents already created for the period.
class _AccrualsStrip extends ConsumerWidget {
  const _AccrualsStrip({required this.org, required this.period});

  final String org;
  final Period period;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final value = ref.watch(
      payrollAccrualsProvider((org: org, period: period)),
    );
    final theme = Theme.of(context);
    return Container(
      key: const Key('payroll-accruals'),
      color: theme.colorScheme.surfaceContainerLow,
      padding: const EdgeInsets.symmetric(
        horizontal: DsPage.gutter,
        vertical: DsSpace.xs,
      ),
      constraints: const BoxConstraints(minHeight: 36),
      alignment: Alignment.centerLeft,
      child: value.when(
        skipLoadingOnReload: true,
        loading: () => const Text('Перевірка нарахувань за період…'),
        error: (e, _) => Text(
          'Не вдалося отримати нарахування: ${describeError(e)}',
          style: TextStyle(color: theme.colorScheme.error),
        ),
        data: (docs) => docs.isEmpty
            ? Text(
                'Нарахування за ${period.label.toLowerCase()} ще не створено. '
                'Натисніть «Розрахувати», щоб заповнити документ.',
              )
            : Wrap(
                spacing: 8,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  const Text('Нарахування за період:'),
                  for (final d in docs)
                    ActionChip(
                      key: Key('accrual-${d.id}'),
                      avatar: DocStatusBadge(
                        status: d.status,
                        iconOnly: true,
                        withTooltip: false,
                      ),
                      label: Text(
                        '${d.number} від ${Fmt.date(d.date)} • '
                        '${d.status.label}'
                        '${d.total == null ? '' : ' • ${Fmt.amount(d.total)}'}',
                      ),
                      onPressed: () =>
                          unawaited(context.push(AppRoutes.document(d.id))),
                    ),
                ],
              ),
      ),
    );
  }
}

class _PeriodReport extends ConsumerWidget {
  const _PeriodReport({
    required this.org,
    required this.period,
    required this.code,
  });

  final String org;
  final Period period;
  final String code;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final key = (org: org, period: period, code: code);
    final value = ref.watch(payrollReportProvider(key));
    return Padding(
      padding: DsPage.body,
      child: AsyncView<FormedReport>(
        value: value,
        onRetry: () => ref.invalidate(payrollReportProvider(key)),
        data: (r) => EmbeddedReport(
          code: code,
          params: r.params,
          result: r.result,
          autofocus: true,
        ),
      ),
    );
  }
}

/// Employee list on the left, payslip of the selected one on the right.
class _PayslipsView extends ConsumerStatefulWidget {
  const _PayslipsView({required this.org, required this.period});

  final String org;
  final Period period;

  @override
  ConsumerState<_PayslipsView> createState() => _PayslipsViewState();
}

class _PayslipsViewState extends ConsumerState<_PayslipsView> {
  String? _employee;

  @override
  Widget build(BuildContext context) {
    final employeesKey = (org: widget.org, period: widget.period);
    final employees = ref.watch(employeesProvider(employeesKey));
    return Padding(
      padding: DsPage.body,
      child: AsyncView<List<PayrollEmployee>>(
        value: employees,
        onRetry: () => ref.invalidate(employeesProvider(employeesKey)),
        data: (list) {
          if (list.isEmpty) {
            return const EmptyState(
              icon: DsIcons.badge,
              message: 'У цьому місяці працівників немає',
            );
          }
          final selected =
              list.where((e) => e.id == _employee).firstOrNull ?? list.first;
          return LayoutBuilder(
            builder: (context, box) {
              final staff = DsCard(
                clipBehavior: Clip.antiAlias,
                child: DenseTable<PayrollEmployee>(
                  semanticsId: 'payroll.employees',
                  key: const Key('payslip-employees'),
                  autofocus: true,
                  rows: list,
                  initialSelected: list.indexOf(selected),
                  onSelectionChanged: (_, e) =>
                      setState(() => _employee = e.id),
                  onActivate: (_, e) => setState(() => _employee = e.id),
                  columns: [
                    GridColumn(
                      id: 'code',
                      role: ColumnRole.code,
                      label: 'Таб. №',
                      value: (e) => e.code,
                    ),
                    GridColumn(
                      id: 'name',
                      label: 'Працівник',
                      value: (e) => e.name,
                      flex: 3,
                    ),
                    GridColumn(
                      id: 'position',
                      label: 'Посада',
                      value: (e) => e.position,
                      flex: 2,
                    ),
                  ],
                ),
              );
              // A phone has no room for the list beside the payslip, so the
              // list goes above it.
              if (DsBreakpoint.isPhone(box.maxWidth)) {
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Expanded(flex: 2, child: staff),
                    const SizedBox(height: DsSpace.lg),
                    Expanded(flex: 3, child: _payslip(selected)),
                  ],
                );
              }
              return Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  SizedBox(width: 340, child: staff),
                  const SizedBox(width: 12),
                  Expanded(child: _payslip(selected)),
                ],
              );
            },
          );
        },
      ),
    );
  }

  Widget _payslip(PayrollEmployee employee) {
    final id = employee.id;
    final key = (org: widget.org, period: widget.period, employee: id);
    final value = ref.watch(payslipProvider(key));
    return AsyncView<ReportResult>(
      value: value,
      onRetry: () => ref.invalidate(payslipProvider(key)),
      data: (r) => EmbeddedReport(
        key: ValueKey('payslip-$id'),
        code: PayrollReports.payslip,
        params: {
          'org': widget.org,
          'period': widget.period.toString(),
          'from': widget.period.fromIso,
          'to': widget.period.toIso,
          'employee': id,
        },
        result: r,
      ),
    );
  }
}
