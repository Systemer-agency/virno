// The person's tables edited from «Особова справа»: «Військовий облік» and the
// periods of «Стаж».
import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/server_permits.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../hr_api.dart';
import 'catalog_row_dialog/catalog_row_dialog.dart';
import 'personal_file_tabs.dart';

/// A table of the person's card that is edited from the personal file, because
/// the client's generic card does not edit catalog tables: «Військовий облік»
/// (`military`) and the periods of «Стаж» (`tenure`).
class PersonTableTab extends ConsumerStatefulWidget {
  const PersonTableTab({
    super.key,
    required this.card,
    required this.org,
    required this.table,
    required this.date,
    required this.onChanged,
    this.header,
  });

  final PersonalCard card;
  final String org;
  final String table;
  final String date;
  final VoidCallback onChanged;
  final Widget? header;

  @override
  ConsumerState<PersonTableTab> createState() => _PersonTableTabState();
}

class _PersonTableTabState extends ConsumerState<PersonTableTab> {
  final _host = GlobalKey<ActionHostState>();

  /// The row under the cursor (an index into the table rows).
  int _selected = 0;

  bool get _military => widget.table == 'military';

  /// The table's rows as `hr.personalCard.get` returns them, with the
  /// references' names (`tck$`).
  List<JsonMap> get _rows =>
      JsonReader(widget.card.person).mapList(widget.table);

  Future<void> _save(List<JsonMap> rows) async {
    await saveCatalogTable(
      ref.read(apiProvider),
      type: HrCodes.person,
      id: widget.card.personId,
      table: widget.table,
      rows: rows,
    );
    widget.onChanged();
  }

  Future<String?> _edit(TableMeta meta, int? index) async {
    final rows = _rows;
    final JsonMap initial;
    if (index != null) {
      initial = rows[index];
    } else if (_military && rows.isNotEmpty) {
      // «Додати зміну»: the latest record with a new date.
      final latest = [...rows]
        ..sort((a, b) => '${b['from'] ?? ''}'.compareTo('${a['from'] ?? ''}'));
      initial = {...deepCopyMap(latest.first), 'from': widget.date};
    } else {
      initial = {
        for (final f in meta.fields)
          if (f.defaultValue != null) f.name: f.defaultValue,
        if (_military) 'from': widget.date,
      };
    }
    final row = await showCatalogRowDialog(
      context,
      title: index == null
          ? (_military ? 'Військовий облік: нова зміна' : 'Новий період стажу')
          : meta.label,
      table: meta,
      row: initial,
      org: widget.org,
    );
    if (row == null || !mounted) return null;
    final next = [...rows];
    if (index == null) {
      next.add(row);
    } else {
      next[index] = row;
    }
    await _save(next);
    return null;
  }

  /// Ins adds a row (the «Додати зміну» / «Додати період» button), Enter / F2
  /// changes the row, Del removes it after a confirmation. The row is the one
  /// under the cursor when the action runs.
  ///
  /// All of them write the person's card («Записати» of the catalog
  /// `hr.person`), so without the right they are disabled with the server's
  /// reason.
  List<AppAction> _actions(TableMeta meta, int count) {
    int current() => _selected.clamp(0, count - 1);
    final write = catalogPermit(ref, HrCodes.person, StandardCommand.edit);
    const noRows = 'Рядків немає';
    return [
      AppAction(
        id: 'add',
        label: _military ? 'Додати зміну' : 'Додати період',
        icon: DsIcons.add,
        shortcut: AppCommands.create,
        primary: true,
        enabled: write.isAllowed,
        disabledReason: write.reason,
        run: () => _edit(meta, null),
      ),
      AppAction(
        id: 'open',
        label: 'Змінити рядок',
        shortcut: AppCommands.open,
        enabled: write.isAllowed && count > 0,
        disabledReason: write.reason ?? noRows,
        run: () => _edit(meta, current()),
      ),
      AppAction(
        id: 'remove',
        label: 'Видалити рядок',
        shortcut: AppCommands.markDeletion,
        enabled: write.isAllowed && count > 0,
        disabledReason: write.reason ?? noRows,
        destructive: true,
        confirm: 'Рядок буде вилучено з картки фізичної особи.',
        run: () async {
          await _save([..._rows]..removeAt(current()));
          return null;
        },
      ),
    ];
  }

  String _enumLabel(TableMeta meta, String field, Object? value) {
    final f = meta.fields.where((x) => x.name == field).firstOrNull;
    return f?.enumValues
            .where((e) => e.value == value?.toString())
            .firstOrNull
            ?.label ??
        personalFileText(value);
  }

  @override
  Widget build(BuildContext context) {
    final tables = ref.watch(hrCatalogTablesProvider(HrCodes.person));
    return AsyncView<List<TableMeta>>(
      value: tables,
      onRetry: () => ref.invalidate(hrCatalogTablesProvider(HrCodes.person)),
      data: (all) {
        final meta = all.where((t) => t.name == widget.table).firstOrNull;
        if (meta == null) {
          return const EmptyState(
            message: 'Сервер не описав таблицю фізичної особи',
          );
        }
        final rows = _rows;
        final indexed = [for (var i = 0; i < rows.length; i++) (i, rows[i])];
        String v((int, JsonMap) r, String f) => personalFileText(r.$2[f]);
        final columns = _military
            ? <GridColumn<(int, JsonMap)>>[
                GridColumn(
                  id: 'from',
                  role: ColumnRole.code,
                  label: 'Діє з',
                  value: (r) => v(r, 'from'),
                ),
                GridColumn(
                  id: 'category',
                  label: 'Категорія',
                  value: (r) => _enumLabel(meta, 'category', r.$2['category']),
                  flex: 3,
                ),
                GridColumn(
                  id: 'rank',
                  label: 'Звання',
                  value: (r) => v(r, 'rank'),
                  flex: 2,
                ),
                GridColumn(
                  id: 'vos',
                  role: ColumnRole.code,
                  label: 'ВОС',
                  value: (r) => v(r, 'vos'),
                ),
                GridColumn(
                  id: 'vodDate',
                  role: ColumnRole.code,
                  label: 'ВОД перевірено',
                  value: (r) => v(r, 'vodDate'),
                ),
                GridColumn(
                  id: 'tck',
                  label: 'ТЦК та СП',
                  value: (r) => personalFileText(r.$2[r'tck$']),
                  flex: 3,
                ),
                GridColumn(
                  id: 'deferralTo',
                  role: ColumnRole.code,
                  label: 'Відстрочка до',
                  value: (r) => v(r, 'deferralTo'),
                ),
              ]
            : <GridColumn<(int, JsonMap)>>[
                GridColumn(
                  id: 'from',
                  role: ColumnRole.date,
                  label: 'З',
                  value: (r) => v(r, 'from'),
                ),
                GridColumn(
                  id: 'to',
                  role: ColumnRole.date,
                  label: 'По',
                  value: (r) => v(r, 'to'),
                ),
                GridColumn(
                  id: 'employer',
                  label: 'Роботодавець',
                  value: (r) => v(r, 'employer'),
                  flex: 3,
                ),
                GridColumn(
                  id: 'position',
                  label: 'Посада',
                  value: (r) => v(r, 'position'),
                  flex: 2,
                ),
                GridColumn(
                  id: 'insurance',
                  role: ColumnRole.code,
                  label: 'Страховий',
                  value: (r) => r.$2['insurance'] == false ? 'ні' : 'так',
                ),
                GridColumn(
                  id: 'general',
                  role: ColumnRole.code,
                  label: 'Загальний',
                  value: (r) => r.$2['general'] == false ? 'ні' : 'так',
                ),
                GridColumn(
                  id: 'document',
                  label: 'Документ',
                  value: (r) => _enumLabel(meta, 'document', r.$2['document']),
                  flex: 2,
                ),
              ];
        return ActionHost(
          key: _host,
          actions: _actions(meta, rows.length),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              ?widget.header,
              Padding(
                padding: DsPage.toolbar,
                child: Row(
                  children: [
                    Expanded(
                      child: _military
                          ? _militaryNow(context, meta)
                          : SectionTitle.minor(meta.label),
                    ),
                    ActionButtons(
                      key: Key('personal-file-add-${widget.table}'),
                      only: const ['add'],
                    ),
                    const ActionMoreButton(),
                  ],
                ),
              ),
              Expanded(
                child: DenseTable<(int, JsonMap)>(
                  key: Key('personal-file-${widget.table}-table'),
                  rows: indexed,
                  emptyText: _military
                      ? 'Облікових даних немає'
                      : 'Періодів стажу до прийняття немає',
                  onSelectionChanged: (i, _) => _selected = i,
                  onActivate: (i, _) {
                    _selected = i;
                    unawaited(_host.currentState?.run('open'));
                  },
                  columns: columns,
                ),
              ),
            ],
          ),
        );
      },
    );
  }

  Widget _militaryNow(BuildContext context, TableMeta meta) {
    final m = widget.card.military;
    if (m == null) {
      return Text(
        'На ${Fmt.date(widget.date)} облікових даних немає',
        style: DsText.muted(context),
      );
    }
    return Text(
      'На ${Fmt.date(widget.date)}: '
      '${_enumLabel(meta, 'category', m['category'])}'
      '${m['rank'] == null || '${m['rank']}'.isEmpty ? '' : ', ${m['rank']}'}'
      '${m['vos'] == null || '${m['vos']}'.isEmpty ? '' : ', ВОС ${m['vos']}'}',
      key: const Key('personal-file-military-now'),
      style: DsText.strong(context),
    );
  }
}

/// «Стаж»: the totals of the tenure over the periods before the hire.
class PersonalFileTenureTab extends ConsumerWidget {
  const PersonalFileTenureTab({
    super.key,
    required this.card,
    required this.org,
    required this.date,
    required this.onChanged,
  });

  final PersonalCard card;
  final String org;
  final String date;
  final VoidCallback onChanged;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final t = card.tenure;
    final summary = Padding(
      padding: DsPage.toolbar,
      child: KeyValueList(
        key: const Key('personal-file-tenure'),
        layout: KeyValueLayout.wrap,
        items: [
          KeyValue('Страховий стаж', t.insurance.label),
          KeyValue('Загальний стаж', t.general.label),
          KeyValue('В організації', t.ours.label),
          KeyValue(
            'Допомога по тимчасовій непрацездатності за стажем',
            t.sickPercent == null ? '—' : '${hoursLabel(t.sickPercent)} %',
          ),
        ],
      ),
    );
    return PersonTableTab(
      card: card,
      org: org,
      table: 'tenure',
      date: date,
      onChanged: onChanged,
      header: summary,
    );
  }
}
