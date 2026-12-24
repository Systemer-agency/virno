import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../cost_mapping_api.dart';
import '../cost_mapping_dialog/cost_mapping_dialog.dart';

/// The text shown when a row's expense item is empty.
const anyExpenseItem = 'будь-яка';

/// The text shown when a row's division is empty.
const anyDivision = 'будь-який';

/// The account column of a record that ends its row.
const endedAccount = '— не діє';

/// «Відповідність витрат класу 8» (menu «Закриття» → «Довідники», processor
/// `closing.costMapping`): the dated information register by which month
/// closing writes off class 8 expenses (Дт 23, 91–94 Кт 80–84; Інструкція
/// № 291, клас 8). A row maps the expense item and (or) the division to a
/// function account from a date. Every row's history is kept, and closed months
/// keep the rows they were closed with.
///
/// Like an information register list in BAS, «На дату» shows the rows in force
/// on that date, and «Усі зміни» every record with its date («— не діє» means
/// the row stopped acting). Ins adds a row, F2 / Enter is «Змінити з дати»
/// (another account for the row from a date), Del is «Припинити дію з дати»,
/// Ctrl+Shift+F5 refreshes. The table sorts by its columns.
class CostMappingPage extends ConsumerStatefulWidget {
  const CostMappingPage({super.key});

  /// The page's address (the server's menu item).
  static const route = '/closing/cost-mapping';

  @override
  ConsumerState<CostMappingPage> createState() => _CostMappingPageState();
}

class _CostMappingPageState extends ConsumerState<CostMappingPage> {
  /// The «На дату» value the user typed; `null` means the business date.
  String? _date;

  /// «Усі зміни»: every record of every row.
  bool _history = false;

  String get _today => ref.read(businessTodayProvider);

  CostMappingQuery? _query(String? org, String date) =>
      org == null ? null : (org: org, date: _history ? null : date);

  void _reload() => ref.invalidate(costMappingRowsProvider);

  Future<String?> _edit(
    String org,
    CostMappingEdit edit, [
    CostMappingRow? row,
  ]) async {
    final saved = await showCostMappingDialog(
      context,
      org: org,
      edit: edit,
      today: _today,
      row: row,
    );
    if (saved == null || !mounted) return null;
    _reload();
    return costMappingSavedText(edit, saved);
  }

  List<AppAction> _actions(String? org, CostMappingRow? row) {
    const noRow = 'Немає вибраного рядка';
    return [
      AppAction(
        id: 'create',
        label: 'Додати рядок',
        icon: Icons.add,
        primary: true,
        shortcut: AppCommands.create,
        enabled: org != null,
        disabledReason: org == null ? 'Немає вибраної організації' : null,
        hint: 'Стаття витрат і (або) підрозділ → рахунок витрат з дати',
        run: () => _edit(org!, CostMappingEdit.create),
      ),
      AppAction(
        id: 'open',
        label: 'Змінити з дати',
        icon: Icons.edit_calendar_outlined,
        shortcut: AppCommands.open,
        enabled: org != null && row != null,
        disabledReason: row == null ? noRow : null,
        hint: 'Інший рахунок витрат цього рядка з дати',
        run: () => _edit(org!, CostMappingEdit.change, row),
      ),
      AppAction(
        id: 'markDeletion',
        label: 'Припинити дію з дати',
        icon: Icons.event_busy_outlined,
        shortcut: AppCommands.markDeletion,
        destructive: true,
        enabled: org != null && row != null && !row.ended,
        disabledReason: row == null
            ? noRow
            : row.ended
            ? 'Рядок уже не діє з ${Fmt.date(row.validFrom)}'
            : null,
        hint: 'З дати закриття місяця не застосовує цей рядок',
        run: () => _edit(org!, CostMappingEdit.end, row),
      ),
      AppAction(
        id: 'refresh',
        label: 'Оновити',
        icon: Icons.refresh,
        shortcut: AppCommands.refresh,
        run: () async {
          _reload();
          return null;
        },
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final org = ref.watch(activeOrgIdProvider);
    final String date = _date ?? ref.watch(businessTodayProvider);
    final query = _query(org, date);
    final value = query == null
        ? const AsyncValue<List<CostMappingRow>>.data([])
        : ref.watch(costMappingRowsProvider(query));
    final accounts = ref.watch(accountsProvider).value ?? const {};
    final muted = Theme.of(context).colorScheme.onSurfaceVariant;
    String account(CostMappingRow r) {
      final code = r.account;
      if (code == null) return endedAccount;
      final name = accounts[code]?.name;
      return name == null || name.isEmpty ? code : '$code $name';
    }

    return PageFrame(
      title: 'Відповідність витрат класу 8',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: DsPage.toolbar,
            child: Text(
              'Закриття місяця списує витрати класу 8 на рахунки 23, 91–94 за '
              'цими рядками. Діє найточніший рядок: стаття і підрозділ, далі '
              'лише стаття, далі лише підрозділ. Якщо рядка немає — рахунок '
              'витрат підрозділу, далі рахунок статті витрат.',
              key: const Key('cost-mapping-hint'),
              style: DsText.muted(context),
            ),
          ),
          Expanded(
            child: ListBuilder<CostMappingRow>(
              id: 'closing.costMapping',
              value: value,
              onRetry: _reload,
              rowKey: (r) =>
                  (r.expenseItem, r.division, _history ? r.validFrom : null),
              actions: (r) => _actions(org, r),
              emptyText: _history
                  ? 'Рядків ще немає'
                  : 'На ${Fmt.date(date)} жоден рядок не діє',
              rowTextStyle: (context, r) => r.ended
                  ? TextStyle(color: muted, fontStyle: FontStyle.italic)
                  : null,
              filters: Wrap(
                spacing: DsSpace.md,
                runSpacing: DsSpace.md,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  SizedBox(
                    width: DsForm.track,
                    child: FieldEditor(
                      key: const Key('cost-mapping-date'),
                      meta: const FieldMeta(
                        name: 'asOf',
                        label: 'На дату',
                        kind: FieldKind.date,
                        required: true,
                        hint: 'Рядки, що діють на цю дату',
                      ),
                      value: date,
                      readOnly: _history,
                      onChanged: (v, _, {required commit}) {
                        if (commit &&
                            v is String &&
                            v.isNotEmpty &&
                            v != date) {
                          setState(() => _date = v);
                        }
                      },
                    ),
                  ),
                  DsCheckboxField(
                    key: const Key('cost-mapping-history'),
                    label: 'Усі зміни',
                    value: _history,
                    onChanged: (v) => setState(() => _history = v),
                  ),
                ],
              ),
              columns: [
                GridColumn(
                  id: 'expenseItem',
                  label: 'Стаття витрат',
                  value: (r) => r.expenseItem == null
                      ? anyExpenseItem
                      : r.expenseItemName ?? r.expenseItem!,
                  flex: 4,
                ),
                GridColumn(
                  id: 'division',
                  label: 'Підрозділ (центр витрат)',
                  value: (r) => r.division == null
                      ? anyDivision
                      : r.divisionName ?? r.division!,
                  flex: 3,
                ),
                GridColumn(
                  id: 'account',
                  label: 'Рахунок витрат',
                  value: account,
                  sortValue: (r) => r.account ?? '',
                  flex: 3,
                ),
                // Shows the address's analytic-type values, which closing puts
                // on the account's side.
                GridColumn(
                  id: 'analytics',
                  label: 'Аналітика',
                  value: (r) => [
                    for (final id in r.analytics.values)
                      r.analyticsNames[id] ?? id,
                  ].join(', '),
                  flex: 3,
                ),
                GridColumn(
                  id: 'validFrom',
                  role: ColumnRole.date,
                  label: 'Діє з',
                  value: (r) => Fmt.date(r.validFrom),
                  sortValue: (r) => r.validFrom,
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
