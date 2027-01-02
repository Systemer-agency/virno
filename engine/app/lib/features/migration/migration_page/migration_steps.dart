import '../../../core/ui/tab_order.dart';
import '../../../core/ui/ds/ds.dart';

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/models/models.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../migration_models.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/actions/action_host/action_host.dart';

/// The field «Дата залишків» of step 1.
const _dateField = FieldMeta(
  name: 'date',
  label: 'Дата залишків',
  kind: FieldKind.date,
);

/// Step 1 «Файли»: the date of the balances, the files and a hint on how to
/// save them in BAS. «Додати файли» (Ins), «Видалити файл» (Del), «Шаблон XLSX»
/// and «Структура файлів» are page actions (`addFiles`, `removeFile`,
/// `template`, `structure`).
class MigrationFilesStep extends StatelessWidget {
  const MigrationFilesStep({
    super.key,
    this.focusNode,
    required this.org,
    required this.date,
    required this.files,
    required this.onDate,
    required this.onSelect,
    required this.busy,
  });

  final String org;
  final String? date;
  final List<MigrationFile> files;
  final ValueChanged<String?> onDate;

  /// The row under the cursor (the file Del removes).
  final ValueChanged<int> onSelect;
  final bool busy;

  /// The main table of the step: the page focuses it when the step opens.
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) => _SidePanes(
    firstFlex: 3,
    secondFlex: 2,
    first: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        // The date, then the buttons of the files.
        TabOrder.fieldsFirst(
          Wrap(
            spacing: DsSpace.md,
            runSpacing: DsSpace.sm,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              SizedBox(
                width: DsForm.track,
                child: FormBuilder(
                  fields: const [_dateField],
                  values: {'date': date},
                  org: org,
                  readOnly: busy,
                  onChanged: (_, v, {repr, required commit}) {
                    if (commit) onDate(v?.toString());
                  },
                ),
              ),
              const ActionButtons(only: ['addFiles', 'template', 'structure']),
            ],
          ),
        ),
        const SizedBox(height: DsSpace.md),
        Expanded(
          child: DsCard(
            clipBehavior: Clip.antiAlias,
            child: DenseTable<MigrationFile>(
              semanticsId: 'migration.files',
              key: const Key('migration-files'),
              autofocus: true,
              focusNode: focusNode,
              emptyText: withHostKey(
                context,
                'Файлів ще немає — додайте списки довідників і ОСВ',
                AppCommands.create,
              ),
              onSelectionChanged: (i, _) => onSelect(i),
              columns: [
                GridColumn(
                  id: 'name',
                  label: 'Файл',
                  value: (f) => f.name,
                  flex: 4,
                ),
                GridColumn(
                  id: 'sizeLabel',
                  role: ColumnRole.amount,
                  label: 'Розмір',
                  value: (f) => f.sizeLabel,
                ),
                GridColumn(
                  id: 'formatLabel',
                  role: ColumnRole.code,
                  label: 'Формат',
                  value: (f) => f.formatLabel,
                ),
              ],
              rows: files,
            ),
          ),
        ),
      ],
    ),
    second: const SingleChildScrollView(child: _BasHint()),
  );
}

class _BasHint extends StatelessWidget {
  const _BasHint();

  @override
  Widget build(BuildContext context) => TitledCard(
    key: const Key('migration-hint'),
    title: 'Як вивантажити з BAS',
    icon: DsIcons.help,
    child: Text(
      'BAS Бухгалтерія 2.x, 1С:Бухгалтерія 8.3 для України (у російському '
      'інтерфейсі — «Еще», «Сохранить как»).\n\n'
      '1. Довідники: відкрийте «Контрагенти» (або інший довідник) → «Ще → '
      'Вивести список…» → позначте колонки (найменування, код за ЄДРПОУ, ІПН, '
      'IBAN…) → «Файл → Зберегти як» → «Лист Excel 2007-… (*.xlsx)».\n\n'
      '2. Залишки: «Звіти → Оборотно-сальдова відомість по рахунку» за '
      'останній місяць до початку обліку. «Налаштування → Групування»: усі '
      'субконто рахунку; «Показники»: БО, кількість, валютна сума, «Розгорнуте '
      'сальдо». Сформуйте → «Зберегти як XLSX», не змінюючи рівнів '
      'групування. Повторіть для кожного рахунку із сальдо: 10х, 13х, 20х, '
      '28х, 30х, 31х, 36х, 37х, 63х, 64х, 65х, 66х, 68х, 40х, 44х.\n\n'
      '3. Основні засоби: список ОЗ з колонками «Інвентарний номер», «Рахунок '
      'обліку», «Дата введення», «Строк», «Метод».\n\n'
      'Можна також одну таблицю залишків (рахунок, субконто 1–3, сальдо Дт / '
      'Кт, кількість, валюта) — див. «Шаблон XLSX». Колонки, формати дат і '
      'сум, приклад рядка кожної таблиці — «Структура файлів». Формати MXL і '
      'XLS не читаються: збережіть файл як XLSX.\n\n'
      'ФОП: переносяться гроші, розрахунки, запаси й податки; різниця '
      'залишків стає власними коштами підприємця (Кт 401).',
      style: DsText.body(context),
    ),
  );
}

/// A file's sheet in the step 2 list.
class SheetRef {
  const SheetRef(this.fileIndex, this.file, this.sheet);

  final int fileIndex;
  final AnalyzedFile file;
  final AnalyzedSheet sheet;
}

/// Step 2 «Розпізнавання»: the files and sheets with their kinds, the
/// columns of the selected sheet with the fields of the program.
class MigrationRecognizeStep extends StatelessWidget {
  const MigrationRecognizeStep({
    super.key,
    this.focusNode,
    required this.analysis,
    required this.selected,
    required this.onSelect,
    required this.onKind,
    required this.onColumnField,
  });

  final List<AnalyzedFile> analysis;
  final int selected;
  final ValueChanged<int> onSelect;
  final void Function(SheetRef sheet, String kind) onKind;
  final void Function(SheetRef sheet, int column, String? field) onColumnField;

  List<SheetRef> get sheets => [
    for (final (i, f) in analysis.indexed)
      for (final s in f.sheets) SheetRef(i, f, s),
  ];

  /// The main table of the step: the page focuses it when the step opens.
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final all = sheets;
    final fileErrors = [
      for (final f in analysis)
        for (final e in f.errors) e.message,
    ];
    final current = selected >= 0 && selected < all.length
        ? all[selected]
        : null;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (fileErrors.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(bottom: DsSpace.sm),
            child: NoticeBanner(
              key: const Key('migration-file-errors'),
              tone: StatusTone.error,
              text: 'Файли, які не вдалося прочитати',
              details: fileErrors,
            ),
          ),
        Expanded(
          child: _SidePanes(
            firstFlex: 2,
            secondFlex: 3,
            first: DsCard(
              clipBehavior: Clip.antiAlias,
              child: DenseTable<SheetRef>(
                semanticsId: 'migration.sheets',
                key: const Key('migration-sheets'),
                autofocus: true,
                focusNode: focusNode,
                initialSelected: selected,
                emptyText: 'Таблиць не знайдено',
                onSelectionChanged: (i, _) => onSelect(i),
                columns: [
                  GridColumn(
                    id: 'file',
                    label: 'Файл',
                    value: (s) => s.sheet.title.isEmpty
                        ? s.file.name
                        : '${s.file.name} › ${s.sheet.title}',
                    flex: 3,
                  ),
                  GridColumn(
                    id: 'kind',
                    label: 'Вид таблиці',
                    value: (s) =>
                        migrationSheetKinds[s.sheet.kind] ??
                        s.sheet.kindLabel ??
                        'не визначено',
                    flex: 2,
                  ),
                  GridColumn(
                    id: 'rows',
                    role: ColumnRole.amount,
                    label: 'Рядків',
                    value: (s) => '${s.sheet.rowCount}',
                  ),
                ],
                rows: all,
              ),
            ),
            second: current == null
                ? const EmptyState(
                    icon: DsIcons.report,
                    message: 'Виберіть таблицю у списку',
                  )
                : _SheetDetails(
                    key: ValueKey(
                      'sheet:${current.fileIndex}:${current.sheet.sheet}',
                    ),
                    sheet: current,
                    onKind: onKind,
                    onColumnField: onColumnField,
                  ),
          ),
        ),
      ],
    );
  }
}

class _SheetDetails extends StatefulWidget {
  const _SheetDetails({
    super.key,
    required this.sheet,
    required this.onKind,
    required this.onColumnField,
  });

  final SheetRef sheet;
  final void Function(SheetRef sheet, String kind) onKind;
  final void Function(SheetRef sheet, int column, String? field) onColumnField;

  @override
  State<_SheetDetails> createState() => _SheetDetailsState();
}

class _SheetDetailsState extends State<_SheetDetails> {
  int _column = 0;

  /// Enter / F2 / F4 on a column: the choice of its field.
  Future<void> _pick(SheetColumn c) async {
    final s = widget.sheet.sheet;
    if (s.isOsv || s.fields.isEmpty) return;
    final options = [(field: '', label: 'не переноситься'), ...s.fields];
    final current = options.indexWhere((o) => o.field == (c.field ?? ''));
    final chosen = await showAppDialog<String>(
      context,
      builder: (context) => AppDialog(
        key: const Key('migration-field-picker'),
        title: 'Поле для колонки «${c.header}»',
        size: DialogSize.small,
        child: DenseTable<({String field, String label})>(
          autofocus: true,
          maxVisibleRows: 12,
          initialSelected: current < 0 ? 0 : current,
          columns: [
            GridColumn(
              id: 'label',
              label: 'Поле програми',
              value: (o) => o.label,
            ),
          ],
          rows: options,
          onActivate: (_, o) => Navigator.of(context).pop(o.field),
        ),
      ),
    );
    if (chosen == null || !mounted) return;
    widget.onColumnField(widget.sheet, c.index, chosen.isEmpty ? null : chosen);
  }

  @override
  Widget build(BuildContext context) {
    final s = widget.sheet.sheet;
    final cols = s.columns;
    final col = _column >= 0 && _column < cols.length ? cols[_column] : null;
    return MigrationFill(
      before: [
        FormBuilder(
          fields: _sheetFields(s, col),
          values: {'kind': s.kind, 'columnField': col?.field},
          onChanged: (name, v, {repr, required commit}) {
            final value = v?.toString();
            if (name == 'kind') {
              if (value != null) widget.onKind(widget.sheet, value);
            } else if (col != null) {
              widget.onColumnField(
                widget.sheet,
                col.index,
                value == null || value.isEmpty ? null : value,
              );
            }
          },
        ),
        if (s.isOsv)
          Padding(
            padding: const EdgeInsets.only(top: DsSpace.sm),
            child: KeyValueList(
              key: const Key('migration-osv'),
              items: [
                KeyValue('Рахунок', s.account ?? ''),
                KeyValue('Період', s.period ?? ''),
                KeyValue('Організація у відомості', s.orgName ?? ''),
                KeyValue(
                  'Рівні групування',
                  [
                    for (final (i, n) in s.levelNames.indexed)
                      '$n → ${i < s.levels.length && s.levels[i].isNotEmpty ? s.levels[i] : 'невідомо'}',
                  ].join('; '),
                ),
              ],
            ),
          ),
        for (final e in s.errors)
          Padding(
            padding: const EdgeInsets.only(top: DsSpace.xs),
            child: NoticeBanner(
              tone: StatusTone.error,
              text: e.message,
              dense: true,
            ),
          ),
        const SizedBox(height: DsSpace.sm),
      ],
      fill: DsCard(
        clipBehavior: Clip.antiAlias,
        child: DenseTable<SheetColumn>(
          semanticsId: 'migration.columns',
          key: const Key('migration-columns'),
          emptyText: 'Колонок не знайдено',
          onSelectionChanged: (i, _) => setState(() => _column = i),
          onActivate: (_, c) => unawaited(_pick(c)),
          onKey: (event, i) {
            if (event is KeyDownEvent &&
                event.logicalKey == LogicalKeyboardKey.f4 &&
                i >= 0 &&
                i < cols.length) {
              unawaited(_pick(cols[i]));
              return KeyEventResult.handled;
            }
            return KeyEventResult.ignored;
          },
          columns: [
            GridColumn(
              id: 'index',
              role: ColumnRole.amount,
              label: '№',
              value: (c) => '${c.index}',
            ),
            GridColumn(
              id: 'header',
              label: 'Заголовок у файлі',
              value: (c) => c.header,
              flex: 3,
            ),
            GridColumn(
              id: 'fieldLabel',
              label: 'Поле програми',
              value: (c) => c.fieldLabel ?? 'не переноситься',
              flex: 3,
            ),
          ],
          rows: cols,
        ),
      ),
      after: [
        if (s.sample.isNotEmpty) ...[
          const SizedBox(height: DsSpace.sm),
          SectionTitle.minor('Перші рядки файлу'),
          DsCard(
            clipBehavior: Clip.antiAlias,
            child: DenseTable<List<String>>(
              semanticsId: 'migration.sample',
              key: const Key('migration-sample'),
              maxVisibleRows: 5,
              columns: [
                for (var i = 0; i < _width(s.sample); i++)
                  GridColumn(
                    // Shows the sheet column by its letter.
                    id: 'column$i',
                    label: _letter(i),
                    value: (r) => i < r.length ? r[i] : '',
                    sortable: false,
                  ),
              ],
              rows: s.sample,
            ),
          ),
        ],
      ],
    );
  }

  /// «Вид таблиці» and, for a list with columns, the field of the column under
  /// the cursor (empty means «не переноситься»).
  static List<FieldMeta> _sheetFields(AnalyzedSheet s, SheetColumn? col) => [
    FieldMeta(
      name: 'kind',
      label: 'Вид таблиці',
      kind: FieldKind.enum_,
      required: true,
      enumValues: [
        for (final e in migrationSheetKinds.entries)
          EnumValue(value: e.key, label: e.value),
      ],
    ),
    if (!s.isOsv && col != null && s.fields.isNotEmpty)
      FieldMeta(
        name: 'columnField',
        label: 'Поле для колонки «${col.header}»',
        kind: FieldKind.enum_,
        enumValues: [
          for (final f in s.fields) EnumValue(value: f.field, label: f.label),
        ],
      ),
  ];

  static int _width(List<List<String>> rows) =>
      rows.fold(0, (m, r) => r.length > m ? r.length : m).clamp(0, 12);

  static String _letter(int i) => String.fromCharCode(65 + i % 26);
}

/// Step 3 «Рахунки»: the account map with the rule, our account, the tax.
class MigrationAccountsStep extends StatelessWidget {
  const MigrationAccountsStep({
    super.key,
    this.focusNode,
    required this.lines,
    required this.onEdit,
    required this.onToggleSkip,
  });

  final List<AccountLine> lines;
  final ValueChanged<AccountLine> onEdit;
  final ValueChanged<AccountLine> onToggleSkip;

  /// The main table of the step: the page focuses it when the step opens.
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final rows = [
      ...lines.where((l) => l.rule == 'error'),
      ...lines.where((l) => l.rule != 'error'),
    ];
    final scheme = Theme.of(context).colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          '${AppCommands.byInput(context, keys: 'Enter або F4 — вказати наш рахунок і податок, пробіл — «Не переносити».', touch: 'Торкніться рядка, щоб вказати наш рахунок і податок або «Не переносити».')} '
          'Рахунки з помилками — першими.',
          style: DsText.caption(context),
        ),
        const SizedBox(height: DsSpace.sm),
        Expanded(
          child: DsCard(
            clipBehavior: Clip.antiAlias,
            child: DenseTable<AccountLine>(
              semanticsId: 'migration.accounts',
              key: const Key('migration-accounts'),
              autofocus: true,
              focusNode: focusNode,
              emptyText: 'У файлах немає залишків',
              onActivate: (_, l) => onEdit(l),
              onKey: (event, i) {
                if (event is! KeyDownEvent || i < 0 || i >= rows.length) {
                  return KeyEventResult.ignored;
                }
                if (event.logicalKey == LogicalKeyboardKey.space) {
                  onToggleSkip(rows[i]);
                  return KeyEventResult.handled;
                }
                if (event.logicalKey == LogicalKeyboardKey.f4) {
                  onEdit(rows[i]);
                  return KeyEventResult.handled;
                }
                return KeyEventResult.ignored;
              },
              columns: [
                GridColumn(
                  id: 'from',
                  role: ColumnRole.code,
                  label: 'Рахунок BAS',
                  value: (l) => l.from,
                ),
                GridColumn(
                  id: 'fromName',
                  label: 'Назва у файлі',
                  value: (l) => l.fromName ?? '',
                  flex: 3,
                ),
                GridColumn(
                  id: 'dr',
                  role: ColumnRole.amount,
                  label: 'Сальдо Дт',
                  value: (l) => Fmt.amount(l.dr),
                ),
                GridColumn(
                  id: 'cr',
                  role: ColumnRole.amount,
                  label: 'Сальдо Кт',
                  value: (l) => Fmt.amount(l.cr),
                ),
                GridColumn(
                  id: 'rule',
                  role: ColumnRole.code,
                  label: 'Правило',
                  value: (l) => migrationRuleLabels[l.rule] ?? l.rule,
                  builder: (context, l) => Text(
                    migrationRuleLabels[l.rule] ?? l.rule,
                    style: l.rule == 'error'
                        ? DsText.body(context).copyWith(color: scheme.error)
                        : null,
                  ),
                ),
                GridColumn(
                  id: 'to',
                  role: ColumnRole.code,
                  label: 'Наш рахунок',
                  value: (l) => l.to ?? '',
                ),
                GridColumn(
                  id: 'tax',
                  role: ColumnRole.code,
                  label: 'Податок',
                  value: (l) => migrationTaxes[l.tax] ?? l.tax ?? '',
                ),
              ],
              rows: rows,
            ),
          ),
        ),
      ],
    );
  }
}

/// Lists of the step «Перегляд» and «Звіт».
class MigrationReportTabs extends StatelessWidget {
  const MigrationReportTabs({
    super.key,
    this.focusNode,
    required this.report,
    required this.tab,
    required this.onTab,
  });

  final MigrationReport report;
  final int tab;
  final ValueChanged<int> onTab;

  /// The main table of the step: the page focuses it when the step opens.
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final r = report;
    final conflicts = [
      for (final i in r.items)
        for (final c in i.conflicts) (item: i, text: c),
    ];
    final tabs = [
      AppTab(
        'Помилки',
        key: const Key('migration-tab-errors'),
        count: r.errors.length,
      ),
      AppTab(
        'Попередження',
        key: const Key('migration-tab-warnings'),
        count: r.warnings.length,
      ),
      AppTab(
        'Довідники',
        key: const Key('migration-tab-items'),
        count: r.items.length,
      ),
      AppTab(
        'Конфлікти',
        key: const Key('migration-tab-conflicts'),
        count: conflicts.length,
      ),
      AppTab(
        'Залишки',
        key: const Key('migration-tab-balances'),
        count: r.accounts.length,
      ),
    ];
    final issueColumns = <GridColumn<MigrationIssue>>[
      GridColumn(
        id: 'file',
        label: 'Файл',
        value: (e) => e.file ?? '',
        flex: 2,
      ),
      GridColumn(
        id: 'row',
        role: ColumnRole.amount,
        label: 'Рядок',
        value: (e) => e.row?.toString() ?? '',
      ),
      GridColumn(
        id: 'account',
        role: ColumnRole.code,
        label: 'Рахунок',
        value: (e) => e.account ?? '',
      ),
      GridColumn(
        id: 'message',
        label: 'Повідомлення',
        value: (e) => e.message,
        flex: 8,
      ),
    ];
    final body = switch (tab) {
      0 => DenseTable<MigrationIssue>(
        semanticsId: 'migration.errors',
        key: const Key('migration-errors'),
        focusNode: focusNode,
        emptyText: 'Помилок немає',
        columns: issueColumns,
        rows: r.errors,
      ),
      1 => DenseTable<MigrationIssue>(
        semanticsId: 'migration.warnings',
        key: const Key('migration-warnings'),
        focusNode: focusNode,
        emptyText: 'Попереджень немає',
        columns: issueColumns,
        rows: r.warnings,
      ),
      2 => DenseTable<MigrationItem>(
        semanticsId: 'migration.items',
        key: const Key('migration-items'),
        focusNode: focusNode,
        emptyText: 'Довідників у файлах немає',
        columns: [
          GridColumn(
            id: 'type',
            role: ColumnRole.code,
            label: 'Довідник',
            value: (i) => migrationTypeLabels[i.type] ?? i.type,
          ),
          GridColumn(
            id: 'action',
            role: ColumnRole.code,
            label: 'Дія',
            value: (i) => migrationActionLabels[i.action] ?? i.action,
          ),
          GridColumn(
            id: 'source',
            label: 'У файлі',
            value: (i) => i.source,
            flex: 3,
          ),
          GridColumn(
            id: 'name',
            label: 'У програмі',
            value: (i) => i.name,
            flex: 3,
          ),
          GridColumn(
            id: 'row',
            label: 'Рядок',
            value: (i) => '${i.file}: ${i.row}',
            flex: 2,
          ),
          GridColumn(
            id: 'changes',
            label: 'Зміни',
            value: (i) => i.message ?? i.changes.join('; '),
            flex: 4,
          ),
        ],
        rows: r.items,
      ),
      3 => DenseTable<({MigrationItem item, String text})>(
        semanticsId: 'migration.conflicts',
        key: const Key('migration-conflicts'),
        focusNode: focusNode,
        emptyText: 'Конфліктів немає',
        columns: [
          GridColumn(
            id: 'name',
            label: 'Елемент',
            value: (c) => c.item.name,
            flex: 3,
          ),
          GridColumn(
            id: 'text',
            label: 'Що відрізняється',
            value: (c) => c.text,
            flex: 6,
          ),
        ],
        rows: conflicts,
      ),
      _ => DenseTable<AccountTotal>(
        semanticsId: 'migration.balances',
        key: const Key('migration-balances'),
        focusNode: focusNode,
        emptyText: 'Залишків немає',
        columns: [
          GridColumn(
            id: 'account',
            role: ColumnRole.code,
            label: 'Рахунок',
            value: (a) => a.account,
          ),
          GridColumn(
            id: 'dr',
            role: ColumnRole.amount,
            label: 'Дт',
            value: (a) => Fmt.amount(a.dr),
            flex: 2,
          ),
          GridColumn(
            id: 'cr',
            role: ColumnRole.amount,
            label: 'Кт',
            value: (a) => Fmt.amount(a.cr),
            flex: 2,
          ),
          GridColumn(
            id: 'qty',
            role: ColumnRole.amount,
            label: 'Кількість',
            value: (a) => a.qty == null ? '' : Fmt.qty(a.qty),
            flex: 1,
          ),
        ],
        rows: r.accounts,
      ),
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        AppTabBar(tabs: tabs, selected: tab, onSelected: onTab),
        Expanded(
          child: AppTabSwitch(
            index: tab,
            child: DsCard(
              margin: EdgeInsets.zero,
              clipBehavior: Clip.antiAlias,
              child: body,
            ),
          ),
        ),
      ],
    );
  }
}

/// The summary of a report.
class MigrationSummary extends StatelessWidget {
  const MigrationSummary({super.key, required this.report, this.done = false});

  final MigrationReport report;

  /// The report of the import (not the preview).
  final bool done;

  @override
  Widget build(BuildContext context) {
    final r = report;
    final scheme = Theme.of(context).colorScheme;
    final diff = double.tryParse(r.difference) ?? 0;
    return KeyValueList(
      key: const Key('migration-summary'),
      layout: KeyValueLayout.wrap,
      items: [
        KeyValue(done ? 'Створено' : 'Буде створено', '${r.created}'),
        KeyValue('Зіставлено', '${r.matched}'),
        KeyValue('Конфлікти', '${r.conflictCount}'),
        KeyValue(
          'Помилки',
          '${r.errorCount}',
          key: const Key('migration-summary-errors'),
          color: r.errorCount > 0 ? scheme.error : null,
        ),
        KeyValue('Попередження', '${r.warningCount}'),
        KeyValue('Дт', Fmt.amount(r.dr)),
        KeyValue('Кт', Fmt.amount(r.cr)),
        KeyValue(
          'Різниця Дт − Кт (рахунок 00)',
          Fmt.amount(r.difference),
          color: diff == 0 ? null : scheme.error,
        ),
      ],
    );
  }
}

/// Two panes of a step side by side, [first] on the left; on a phone they are
/// stacked, [first] on top (side by side, each would be only a few letters
/// wide). [firstFlex] and [secondFlex] share the width, or on a phone the
/// height.
class _SidePanes extends StatelessWidget {
  const _SidePanes({
    required this.first,
    required this.second,
    this.firstFlex = 1,
    this.secondFlex = 1,
  });

  final Widget first;
  final Widget second;
  final int firstFlex;
  final int secondFlex;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final phone = DsBreakpoint.isPhone(constraints.maxWidth);
      return Flex(
        direction: phone ? Axis.vertical : Axis.horizontal,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Expanded(flex: firstFlex, child: first),
          SizedBox(
            width: phone ? null : DsPage.blockGap,
            height: phone ? DsSpace.md : null,
          ),
          Expanded(flex: secondFlex, child: second),
        ],
      );
    },
  );
}

/// A column of [before], [fill] and [after], where [fill] takes the rest of the
/// height. A phone has no height for all of them at once: the column scrolls
/// there, and [fill] keeps [DsForm.tableMinHeight].
class MigrationFill extends StatelessWidget {
  const MigrationFill({
    super.key,
    required this.before,
    required this.fill,
    this.after = const [],
  });

  final List<Widget> before;
  final Widget fill;
  final List<Widget> after;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final phone = DsBreakpoint.isPhone(constraints.maxWidth);
      final column = Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ...before,
          if (phone)
            SizedBox(height: DsForm.tableMinHeight, child: fill)
          else
            Expanded(child: fill),
          ...after,
        ],
      );
      return phone ? SingleChildScrollView(child: column) : column;
    },
  );
}
