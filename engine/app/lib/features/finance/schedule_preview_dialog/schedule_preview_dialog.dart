import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../finance_api.dart';

/// The payment schedule that «Розрахувати графік» on the contract card
/// calculates (`finance.schedule.calculate`), without saving anything. With
/// [canCreate], the dialog offers «Створити графік» (Ctrl+Enter) and returns
/// [SchedulePreviewAction.create] when it is chosen; it returns `null` when
/// closed (Esc).
Future<SchedulePreviewAction?> showSchedulePreviewDialog(
  BuildContext context, {
  required FinanceSchedule schedule,
  required String contract,
  bool canCreate = false,
}) => showAppDialog<SchedulePreviewAction>(
  context,
  builder: (_) => SchedulePreviewDialog(
    schedule: schedule,
    contract: contract,
    canCreate: canCreate,
  ),
);

/// What the schedule preview was closed with.
enum SchedulePreviewAction {
  /// «Створити графік»: a new «Графік платежів» of the contract.
  create,
}

class SchedulePreviewDialog extends StatelessWidget {
  const SchedulePreviewDialog({
    super.key,
    required this.schedule,
    required this.contract,
    this.canCreate = false,
  });

  final FinanceSchedule schedule;

  /// The contract's name, for the title.
  final String contract;
  final bool canCreate;

  @override
  Widget build(BuildContext context) {
    final s = schedule;
    return AppDialog(
      key: const Key('finance-schedule-preview'),
      title: contract.trim().isEmpty
          ? 'Графік платежів (попередньо)'
          : 'Графік платежів: $contract (попередньо)',
      size: DialogSize.large,
      closeButton: true,
      dismiss: DialogDismiss.close,
      dismissKey: const Key('finance-schedule-close'),
      dismissAutofocus: false,
      primary: canCreate
          ? DialogPrimary.button(
              key: const Key('finance-schedule-create'),
              onPressed: () =>
                  Navigator.of(context).pop(SchedulePreviewAction.create),
              label: KeyLabel(
                AppCommands.withKey(
                  context,
                  'Створити графік',
                  AppCommands.submit,
                ),
              ),
            )
          : null,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            canCreate
                ? 'Розрахунок за умовами договору без запису. Щоб графік діяв, '
                      'створіть документ «Графік платежів».'
                : 'Розрахунок за умовами картки без запису. Щоб створити '
                      'документ «Графік платежів», спершу запишіть договір.',
            style: DsText.muted(context),
          ),
          const SizedBox(height: DsSpace.md),
          Expanded(
            child: DenseTable<FinanceScheduleRow>(
              key: const Key('finance-schedule-rows'),
              rows: s.rows,
              autofocus: true,
              sortPrefsId: 'financeSchedulePreview',
              emptyText: 'За цими умовами платежів немає',
              columns: [
                GridColumn(
                  id: 'number',
                  role: ColumnRole.amount,
                  label: '№',
                  value: (r) => '${r.number}',
                ),
                GridColumn(
                  id: 'date',
                  role: ColumnRole.date,
                  label: 'Дата платежу',
                  value: (r) => Fmt.date(r.date),
                ),
                GridColumn(
                  id: 'days',
                  role: ColumnRole.amount,
                  label: 'Днів',
                  value: (r) => r.days == null ? '' : '${r.days}',
                ),
                GridColumn(
                  id: 'principal',
                  role: ColumnRole.amount,
                  label: 'Основна сума',
                  value: (r) => Fmt.amount(r.principal),
                ),
                GridColumn(
                  id: 'interest',
                  role: ColumnRole.amount,
                  label: 'Відсотки',
                  value: (r) => Fmt.amount(r.interest),
                ),
                GridColumn(
                  id: 'total',
                  role: ColumnRole.amount,
                  label: 'Разом до сплати',
                  value: (r) => Fmt.amount(r.total),
                ),
                GridColumn(
                  id: 'balance',
                  role: ColumnRole.amount,
                  label: 'Залишок тіла',
                  value: (r) => Fmt.amount(r.balance),
                ),
              ],
              footer: GridFooter(
                key: const Key('finance-schedule-totals'),
                children: [
                  Text('Платежів: ${s.rows.length}'),
                  Text('Основна сума: ${Fmt.amount(s.principal)}'),
                  Text('Відсотки: ${Fmt.amount(s.interest)}'),
                  Text('Разом: ${Fmt.amount(s.total)}'),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}
