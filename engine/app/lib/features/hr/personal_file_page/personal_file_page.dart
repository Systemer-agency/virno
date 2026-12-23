import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/format/search_text.dart';
import '../../../core/models/models.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_target/action_target.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../catalogs/catalog_item_dialog/catalog_item_dialog.dart';
import '../../history/catalog_history_dialog/catalog_history_dialog.dart';
import '../../print/print_actions.dart';
import '../hr_api.dart';
import '../hr_routes.dart';
import 'person_table_tab.dart';
import 'personal_file_tabs.dart';
import 'vacations_tab.dart';

/// Tabs of «Особова справа» (`/hr/personal-file?tab=`).
enum PersonalFileTab {
  general('Загальне'),
  history('Кадрова історія'),
  vacations('Відпустки'),
  time('Час'),
  military('Військовий облік'),
  tenure('Стаж'),
  print('Друк');

  const PersonalFileTab(this.label);

  final String label;

  static PersonalFileTab parse(String? wire) =>
      values.where((t) => t.name == wire).firstOrNull ?? general;
}

typedef _CardKey = ({String org, String employee, String date});

/// The employees on a date; a change of a document or of a catalog
/// reloads them.
final _employeesProvider = FutureProvider.autoDispose
    .family<List<HrEmployee>, ({String org, String date})>((ref, key) {
      reloadOnChanges(ref, (c) => c.isDocument || c.isCatalog);
      return ref.watch(hrApiProvider).employees(key.org, key.date);
    });

/// `hr.personalCard.get` of an employee on a date; a change of a document
/// or of a catalog reloads it.
final personalCardProvider = FutureProvider.autoDispose
    .family<PersonalCard, _CardKey>((ref, key) {
      reloadOnChanges(ref, (c) => c.isDocument || c.isCatalog);
      return ref
          .watch(hrApiProvider)
          .personalCard(org: key.org, employee: key.employee, date: key.date);
    });

/// «Особова справа»: the employees on the left (search, «працюють на дату») and
/// the file of the selected one on the right, with the tabs «Загальне»,
/// «Кадрова історія», «Відпустки», «Час», «Військовий облік», «Стаж», «Друк»,
/// from `hr.personalCard.get` on the chosen date.
///
/// Keys: typing in the list searches; ↑↓; Enter / F2 open the employee's card;
/// Ctrl+PgUp / Ctrl+PgDn switch tabs; Ctrl+H is «Історія змін»; Ctrl+P prints
/// П-2; Ctrl+Shift+F5: оновити.
class PersonalFilePage extends ConsumerStatefulWidget {
  const PersonalFilePage({super.key, this.employee, this.tab});

  final String? employee;
  final String? tab;

  @override
  ConsumerState<PersonalFilePage> createState() => _PersonalFilePageState();
}

class _PersonalFilePageState extends ConsumerState<PersonalFilePage> {
  String? _employee;
  String? _date;
  bool _workingOnly = true;
  final _search = TextEditingController();
  final _listFocus = FocusNode(debugLabel: 'personal-file-list');

  @override
  void initState() {
    super.initState();
    _employee = widget.employee;
  }

  @override
  void dispose() {
    _search.dispose();
    _listFocus.dispose();
    super.dispose();
  }

  void _refresh() => ref
    ..invalidate(_employeesProvider)
    ..invalidate(personalCardProvider);

  Future<String?> _openEmployee(String id) async {
    await showCatalogItemDialog(context, type: HrCodes.employee, id: id);
    if (mounted) _refresh();
    return null;
  }

  Future<String?> _history(String id, String name) async {
    await showAppDialog<CatalogItem>(
      context,
      builder: (_) => CatalogHistoryDialog(
        type: HrCodes.employee,
        id: id,
        title: 'Працівник: $name',
      ),
    );
    if (mounted) _refresh();
    return null;
  }

  Future<String?> _printCard(String org, String employee, String date) async {
    await openPrintForm(
      context,
      ref.read(pdfOpenerProvider),
      ReportPrint(HrCodes.personalCardReport, {
        'org': org,
        'employee': employee,
        'date': date,
      }, form: HrCodes.personalCardForm),
    );
    return null;
  }

  /// The file's commands: Ctrl+H is «Історія змін», F2 opens the employee's
  /// card, Ctrl+P prints П-2 (its button is on the «Друк» tab), Ctrl+Shift+F5:
  /// оновити (the icon button on the bar).
  List<AppAction> _actions(String org, HrEmployee? selected, String date) => [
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
    if (selected != null) ...[
      AppAction(
        id: 'history',
        label: 'Історія змін',
        icon: Icons.history,
        shortcut: const SingleActivator(LogicalKeyboardKey.keyH, control: true),
        run: () => _history(selected.id, selected.name),
      ),
      AppAction(
        id: 'journal',
        label: 'Кадровий журнал',
        run: () async {
          context.go(HrRoutes.journal(employee: selected.id));
          return null;
        },
      ),
      AppAction(
        id: 'openCard',
        label: 'Картка працівника',
        shortcut: AppCommands.open,
        primary: true,
        run: () => _openEmployee(selected.id),
      ),
    ],
  ];

  List<HrEmployee> _filter(List<HrEmployee> all) {
    final q = searchFold(_search.text.trim());
    return [
      for (final e in all)
        if ((!_workingOnly || e.employed) &&
            (q.isEmpty ||
                searchFold(e.name).contains(q) ||
                searchFold(e.code).contains(q) ||
                searchFold(e.position).contains(q)))
          e,
    ];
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
        title: 'Особова справа',
        child: EmptyState(message: 'Оберіть організацію'),
      );
    }
    final employees = ref.watch(_employeesProvider((org: org, date: date)));
    final list = _filter(employees.value ?? const []);
    final selectedId = _employee ?? (list.isEmpty ? null : list.first.id);
    final selected = (employees.value ?? const <HrEmployee>[])
        .where((e) => e.id == selectedId)
        .firstOrNull;
    return ActionHost(
      actions: [
        ..._actions(org, selected, date),
        if (selectedId != null)
          AppAction(
            id: 'printCard',
            label: 'Друк',
            icon: Icons.print_outlined,
            shortcut: AppCommands.print,
            primary: true,
            run: () => _printCard(org, selectedId, date),
          ),
      ],
      child: PageFrame(
        // Tab and Enter move through the fields, then to the buttons
        fieldsFirst: true,
        title: selected == null
            ? 'Особова справа'
            : 'Особова справа: ${selected.name}',
        subtitle: selected == null
            ? null
            : [
                'таб. № ${selected.code}',
                if (selected.position.isNotEmpty) selected.position,
                'на ${Fmt.date(date)}',
              ].join(' • '),
        busy: employees.isLoading,
        actions: [
          // The icon is the target of the action «Оновити» (Ctrl+Shift+F5).
          ActionTarget(
            ids: const {'refresh'},
            child: ToolbarIconButton(
              key: const Key('personal-file-refresh'),
              tooltip: AppCommands.withKey(
                context,
                'Оновити',
                AppCommands.refresh,
              ),
              icon: Icons.refresh,
              onPressed: _refresh,
            ),
          ),
          const ActionButtons(only: ['history', 'journal', 'openCard']),
          const ActionMoreButton(),
        ],
        child: Padding(
          padding: DsPage.body,
          child: LayoutBuilder(
            builder: (context, box) {
              final phone = DsBreakpoint.isPhone(box.maxWidth);
              final staff = _employeeList(context, employees, list, selectedId);
              final file = selectedId == null
                  ? const Card(
                      child: EmptyState(
                        icon: Icons.badge_outlined,
                        message: 'Оберіть працівника',
                      ),
                    )
                  : Card(
                      clipBehavior: Clip.antiAlias,
                      child: _file(
                        context,
                        org,
                        selectedId,
                        date,
                        phone: phone,
                      ),
                    );
              // A phone has no room for the list beside the file, so the list
              // goes above it.
              if (phone) {
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Expanded(flex: 2, child: staff),
                    const SizedBox(height: DsPage.gap),
                    Expanded(flex: 3, child: file),
                  ],
                );
              }
              return Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  SizedBox(width: 280, child: staff),
                  const SizedBox(width: DsPage.gap),
                  Expanded(child: file),
                ],
              );
            },
          ),
        ),
      ),
    );
  }

  Widget _employeeList(
    BuildContext context,
    AsyncValue<List<HrEmployee>> value,
    List<HrEmployee> list,
    String? selectedId,
  ) => Card(
    clipBehavior: Clip.antiAlias,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: DsPage.toolbar,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              DsSearchField(
                key: const Key('personal-file-search'),
                list: _listFocus,
                controller: _search,
                hint: 'ПІБ, табельний номер, посада',
                onChanged: (_) => setState(() {}),
              ),
              const SizedBox(height: DsSpace.sm),
              AppSegmented<bool>(
                key: const Key('personal-file-working'),
                segments: const [
                  AppSegment(
                    true,
                    'Працюють',
                    tooltip: 'Працюють на дату справи',
                  ),
                  AppSegment(false, 'Усі'),
                ],
                selected: _workingOnly,
                onChanged: (v) => setState(() => _workingOnly = v),
              ),
            ],
          ),
        ),
        Expanded(
          child: AsyncView<List<HrEmployee>>(
            value: value,
            onRetry: _refresh,
            data: (_) => DenseTable<HrEmployee>(
              key: const Key('personal-file-employees'),
              focusNode: _listFocus,
              autofocus: true,
              rows: list,
              sortPrefsId: 'hr.personalFile',
              initialSelected: list
                  .indexWhere((e) => e.id == selectedId)
                  .clamp(0, list.isEmpty ? 0 : list.length - 1),
              emptyText: 'Працівників не знайдено',
              onSelectionChanged: (_, e) => setState(() => _employee = e.id),
              onActivate: (_, e) => unawaited(_openEmployee(e.id)),
              onKey: (event, _) {
                final ch = event.character;
                if (event is KeyDownEvent &&
                    ch != null &&
                    ch.trim().isNotEmpty &&
                    !HardwareKeyboard.instance.isControlPressed &&
                    !AppCommands.primaryHeld &&
                    !HardwareKeyboard.instance.isAltPressed) {
                  _search.text = '${_search.text}$ch';
                  setState(() {});
                  return KeyEventResult.handled;
                }
                if (event is KeyDownEvent &&
                    event.logicalKey == LogicalKeyboardKey.backspace &&
                    _search.text.isNotEmpty) {
                  _search.text = _search.text.substring(
                    0,
                    _search.text.length - 1,
                  );
                  setState(() {});
                  return KeyEventResult.handled;
                }
                return KeyEventResult.ignored;
              },
              rowTextStyle: (context, e) =>
                  e.employed ? null : DsText.muted(context),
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
              ],
            ),
          ),
        ),
      ],
    ),
  );

  /// The file of [employee] on [date]: its tabs, with «На дату» at the end of
  /// the tab strip. On a [phone] the date is above the tabs, so the strip keeps
  /// its width for the tabs.
  Widget _file(
    BuildContext context,
    String org,
    String employee,
    String date, {
    required bool phone,
  }) {
    final key = (org: org, employee: employee, date: date);
    final value = ref.watch(personalCardProvider(key));
    final dateField = SizedBox(
      width: 150,
      child: FieldEditor(
        key: const ValueKey('personal-file-date'),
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
    );
    final tabs = SectionTabs(
      key: ValueKey('personal-file-tabs-$employee'),
      initialIndex: PersonalFileTab.parse(widget.tab).index,
      tabs: [
        for (final t in PersonalFileTab.values)
          AppTab(t.label, key: Key('personal-file-tab-${t.name}')),
      ],
      trailing: [if (!phone) dateField],
      children: [
        for (final t in PersonalFileTab.values)
          AsyncView<PersonalCard>(
            value: value,
            onRetry: () => ref.invalidate(personalCardProvider(key)),
            data: (card) => _tab(context, t, org, employee, date, card),
          ),
      ],
    );
    if (!phone) return tabs;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: DsPage.toolbar,
          child: Align(
            alignment: AlignmentDirectional.centerStart,
            child: dateField,
          ),
        ),
        Expanded(child: tabs),
      ],
    );
  }

  Widget _tab(
    BuildContext context,
    PersonalFileTab tab,
    String org,
    String employee,
    String date,
    PersonalCard card,
  ) => switch (tab) {
    PersonalFileTab.general => PersonalFileGeneralTab(
      card: card,
      onOpenEmployee: () => unawaited(_openEmployee(employee)),
      onOpenPerson: () async {
        await showCatalogItemDialog(
          context,
          type: HrCodes.person,
          id: card.personId,
        );
        if (mounted) _refresh();
      },
    ),
    PersonalFileTab.history => PersonalFileHistoryTab(card: card),
    PersonalFileTab.vacations => PersonalFileVacationsTab(
      org: org,
      employee: employee,
      card: card,
    ),
    PersonalFileTab.time => PersonalFileTimeTab(card: card, date: date),
    PersonalFileTab.military => PersonTableTab(
      card: card,
      org: org,
      table: 'military',
      date: date,
      onChanged: _refresh,
    ),
    PersonalFileTab.tenure => PersonalFileTenureTab(
      card: card,
      org: org,
      date: date,
      onChanged: _refresh,
    ),
    PersonalFileTab.print => const PersonalFilePrintTab(),
  };
}
