import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/decimal.dart';
import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../shell/routes.dart';
import '../erpn_status_chip.dart';
import 'tax_invoice_registry.dart';
import '../vat_api.dart';
import '../vat_models.dart';
import '../../../core/ui/actions/push_page.dart';
import 'vat_tab_body.dart';

/// A deadline row classified on the business date.
class DeadlineRow {
  const DeadlineRow({
    required this.item,
    required this.state,
    required this.days,
  });

  final VatDeadline item;
  final DeadlineState state;
  final int days;

  /// The row's penalty as computed by the server (`vat.deadline.list`).
  String? get penalty => item.penalty;
}

/// Classifies deadlines on [today] and sorts the most urgent first
/// (overdue, due today, due soon, in time, done).
List<DeadlineRow> buildDeadlineRows(
  List<VatDeadline> deadlines,
  DateTime today,
) {
  final rows = <DeadlineRow>[
    for (final d in deadlines)
      if (classifyDeadline(deadline: d.deadline, status: d.status, today: today)
          case (:final state, :final days))
        DeadlineRow(item: d, state: state, days: days),
  ];
  rows.sort((a, b) {
    final s = a.state.index.compareTo(b.state.index);
    if (s != 0) return s;
    return a.item.deadline.compareTo(b.item.deadline);
  });
  return rows;
}

/// Registration deadlines of the invoices issued in the period.
class VatDeadlinesView extends ConsumerStatefulWidget {
  const VatDeadlinesView({super.key, required this.org, required this.period});

  final String org;
  final Period period;

  @override
  ConsumerState<VatDeadlinesView> createState() => _VatDeadlinesViewState();
}

class _VatDeadlinesViewState extends ConsumerState<VatDeadlinesView> {
  bool _openOnly = false;

  ({String org, String from, String to}) get _key =>
      (org: widget.org, from: widget.period.fromIso, to: widget.period.toIso);

  void _refresh() {
    ref
      ..invalidate(vatDeadlinesProvider(_key))
      ..invalidate(vatDeadlineTotalsProvider(_key));
  }

  Future<void> _open(DeadlineRow row) async {
    await pushPage(context, AppRoutes.document(row.item.docId));
    if (mounted) _refresh();
  }

  @override
  Widget build(BuildContext context) {
    final value = ref.watch(vatDeadlinesProvider(_key));
    final totals = ref.watch(vatDeadlineTotalsProvider(_key)).value;
    final today = ref.watch(businessTodayProvider);
    final theme = Theme.of(context);
    return Padding(
      padding: DsPage.body,
      child: AsyncView<List<VatDeadline>>(
        value: value,
        onRetry: _refresh,
        data: (deadlines) {
          final all = buildDeadlineRows(deadlines, today);
          final rows = _openOnly
              ? all.where((r) => r.item.status.isOpen).toList()
              : all;
          int count(DeadlineState s) => all.where((r) => r.state == s).length;
          return ActionHost(
            actions: [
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
            ],
            child: vatHeadOverTable(
              context,
              head: [
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    DsCheckboxField.inline(
                      key: const Key('deadlines-open-only'),
                      label: 'Лише незареєстровані',
                      value: _openOnly,
                      onChanged: (v) => setState(() => _openOnly = v),
                    ),
                    _Counter(
                      label: 'Прострочено',
                      count: count(DeadlineState.overdue),
                      tone: StatusTone.error,
                    ),
                    _Counter(
                      label: 'Строк сьогодні',
                      count: count(DeadlineState.dueToday),
                      tone: StatusTone.warning,
                    ),
                    _Counter(
                      label: 'До 3 днів',
                      count: count(DeadlineState.dueSoon),
                      tone: StatusTone.warning,
                    ),
                    if (totals case final totals? when totals.hasPenalties)
                      Text(
                        'Штрафи: ${Fmt.amount(totals.penalties)} грн',
                        key: const Key('deadlines-penalties'),
                        style: TextStyle(
                          color: theme.colorScheme.error,
                          fontWeight: DsFontWeight.strong,
                        ),
                      ),
                    const ActionButtons(),
                  ],
                ),
                const SizedBox(height: 4),
                Text(
                  'Воєнний стан: ПН, складені з 1 по 15 число, реєструються до 5-го, '
                  'з 16 по останнє число — до 18-го числа наступного місяця.',
                  style: theme.textTheme.bodySmall,
                ),
                const SizedBox(height: 8),
              ],
              table: DsCard(
                clipBehavior: Clip.antiAlias,
                child: DenseTable<DeadlineRow>(
                  sortPrefsId: 'vat.deadlines',
                  // With autofocus, the keys of the tab (Enter, Ctrl+Shift+F5)
                  // work without a click.
                  autofocus: true,
                  rows: rows,
                  emptyText: _openOnly
                      ? 'Усі ПН періоду зареєстровано'
                      : 'За період немає ПН зі строками реєстрації',
                  onActivate: (_, r) => unawaited(_open(r)),
                  rowTextStyle: (context, r) {
                    final tone = deadlineTone(r.state);
                    if (tone == null) return null;
                    final style = TextStyle(
                      color: theme.colorScheme.toneColor(tone),
                    );
                    return tone == StatusTone.error ? style.strong : style;
                  },
                  columns: [
                    GridColumn(
                      id: 'number',
                      role: ColumnRole.code,
                      label: 'Номер',
                      value: (r) => r.item.number,
                    ),
                    GridColumn(
                      id: 'deadline',
                      role: ColumnRole.status,
                      strong: true,
                      label: 'Граничний строк',
                      value: (r) => Fmt.date(r.item.deadline),
                      builder: (context, r) => DeadlineCell(
                        deadline: r.item.deadline,
                        status: r.item.status,
                        today: today,
                      ),
                    ),
                    GridColumn(
                      id: 'state',
                      role: ColumnRole.date,
                      label: 'Строк',
                      value: (r) => r.state == DeadlineState.done
                          ? 'Зареєстровано'
                          : deadlineHint(r.state, r.days),
                      flex: 2,
                    ),
                    GridColumn(
                      id: 'status',
                      role: ColumnRole.status,
                      label: 'Стан ЄРПН',
                      value: (r) => r.item.status.labelOr(r.item.rawStatus),
                      builder: (context, r) => ErpnStatusChip(
                        status: r.item.status,
                        rawStatus: r.item.rawStatus,
                      ),
                    ),
                    GridColumn(
                      id: 'penalty',
                      role: ColumnRole.amount,
                      label: 'Штраф, грн',
                      value: (r) {
                        final p = r.penalty == null
                            ? null
                            : Decimal.tryParse(r.penalty!);
                        return p == null || p.isZero
                            ? ''
                            : Fmt.amount(r.penalty);
                      },
                    ),
                  ],
                ),
              ),
            ),
          );
        },
      ),
    );
  }
}

/// «Прострочено: 2»: a count in the pill of its [tone]; a zero count is
/// neutral.
class _Counter extends StatelessWidget {
  const _Counter({
    required this.label,
    required this.count,
    required this.tone,
  });

  final String label;
  final int count;
  final StatusTone tone;

  @override
  Widget build(BuildContext context) => StatusPill(
    tone: count > 0 ? tone : StatusTone.neutral,
    label: '$label: $count',
  );
}
