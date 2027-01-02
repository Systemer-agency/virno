import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/search_text.dart';
import '../../../core/models/models.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/providers.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui_prefs.dart';
import '../../sections/sections_provider.dart';
import '../report_logic.dart';
import '../report_prefs.dart';
import '../report_slots.dart';

/// «Звіти»: all reports from `meta.reports`, favourites first, then grouped by
/// module. Ctrl+D (or the star) adds the selected report to favourites (stored
/// in the database, `ReportPrefsNotifier`); Ctrl+F jumps to the search. The
/// page opens from «Звітність» → «Усі звіти» and from the dashboard's «Обрані
/// звіти» card. A report that opens only from another one (`drillOnly`) is not
/// listed. Modules add rows, buttons and row keys through [reportViewer] (the
/// report builder: «Власні звіти», «Шаблони конструктора»).
///
/// Reports of modules the organization does not use (not placed in any of its
/// visible sections: ФОП, виробництво, роздріб for a trading ТОВ) are hidden
/// until «Показати всі».
///
/// Favourite reports stay visible regardless.
class ReportListPage extends ConsumerStatefulWidget {
  const ReportListPage({super.key});

  @override
  ConsumerState<ReportListPage> createState() => _ReportListPageState();
}

class _ReportListPageState extends ConsumerState<ReportListPage> {
  final _search = TextEditingController();
  final _searchFocus = FocusNode(debugLabel: 'report-search');

  /// The table's focus node: ↓ and Enter in the search move there.
  final _table = FocusNode(debugLabel: 'report-list');
  bool _onlyFavourites = false;
  bool _showAll = false;

  /// The row under the cursor of the table (an index into its rows): the
  /// actions are for it.
  int _selected = 0;

  @override
  void dispose() {
    _search.dispose();
    _searchFocus.dispose();
    _table.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final reports = ref.watch(reportsMetaProvider);
    final prefs = ref.watch(reportPrefsProvider);
    final q = searchFold(_search.text.trim());
    final extensions = reportExtensionsOf(ref.watch(activeModulesProvider));
    final listCtx = ReportListContext(context: context, ref: ref, search: q);
    // Read even when only favourites are shown, so that what they watch stays
    // loaded.
    final leading = extensions.listLeading(listCtx);
    final trailing = extensions.listTrailing(listCtx);
    final moduleActions = extensions.listActions(listCtx);
    // Codes only in the developer view.
    final showCodes = ref.watch(
      interfacePrefsProvider.select((p) => p.showTechCodes),
    );
    // The groups are the modules' (`system.info.get`): the list waits for
    // them as for the reports.
    final info = ref.watch(systemInfoProvider);
    final modules = info.value?.modules ?? const <ModuleInfo>[];
    String module(ReportMeta r) => reportGroupOf(r.module, modules);
    // Reports placed in the sections the organization uses; empty while
    // the sections load (then nothing is hidden).
    final used = <String>{
      for (final s in ref.watch(visibleSectionsProvider))
        for (final g in s.groups)
          for (final i in g.items)
            if (i.kind == MenuItemKind.report && i.visible) i.code,
    };
    // The reports the user may run. The server's menu leaves out the others,
    // and «Показати всі» does not bring them back.
    final shows = menuShowsOf(ref.watch(menuAccessProvider));
    final runnable = [
      for (final r in reports.value ?? const <ReportMeta>[])
        if (shows((kind: MenuItemKind.report, code: r.code))) r,
    ];
    final reportsRows =
        [
          for (final r in runnable)
            if (!r.drillOnly &&
                (!_onlyFavourites || prefs.isFavourite(r.code)) &&
                (_showAll || isUsedReport(r, used, prefs)) &&
                (q.isEmpty ||
                    searchFold(r.label).contains(q) ||
                    r.code.contains(q) ||
                    searchFold(module(r)).contains(q)))
              r,
        ]..sort((a, b) {
          final fa = prefs.isFavourite(a.code);
          final fb = prefs.isFavourite(b.code);
          if (fa != fb) return fa ? -1 : 1;
          final m = compareUk(module(a), module(b));
          return m != 0 ? m : compareUk(a.label, b.label);
        });
    // Order: favourites, then module rows that go before the ready reports (the
    // user's own reports), the ready reports by module, and last the module
    // rows that go after them (the templates).
    final favourites = [
      for (final r in reportsRows)
        if (prefs.isFavourite(r.code)) r,
    ];
    final rows = <ReportEntry>[
      for (final r in favourites) ReportEntry.report(r, group: module(r)),
      if (!_onlyFavourites) ...leading,
      for (final r in reportsRows)
        if (!prefs.isFavourite(r.code)) ReportEntry.report(r, group: module(r)),
      if (!_onlyFavourites) ...trailing,
    ];
    final current = rows.isEmpty
        ? null
        : rows[_selected.clamp(0, rows.length - 1)];
    final markDeleted = current?.markDeleted;
    final actions = [
      ...moduleActions,
      // Del on a row that a module allows marking (a saved variant): there is
      // no button, only the table's key (the row asks and reports by itself).
      AppAction(
        id: 'markDeletion',
        label: 'Позначити на вилучення',
        shortcut: AppCommands.markDeletion,
        enabled: markDeleted != null,
        run: () async {
          await markDeleted!(context, ref);
          return null;
        },
      ),
    ];
    return ActionHost(
      actions: actions,
      // Ctrl+F jumps from the table to the search.
      child: DsFindScope(
        search: _searchFocus,
        controller: _search,
        child: PageFrame(
          // Tab and Enter move through the fields, then to the buttons
          fieldsFirst: true,
          title: 'Звіти',
          actions: [
            if (moduleActions.isNotEmpty)
              ActionButtons(only: [for (final a in moduleActions) a.id]),
            // «Позначити на вилучення» (Del) for a row that a module allows
            // marking.
            const ActionMoreButton(),
            if (hiddenCount(runnable, used, prefs) case final n
                when n > 0 || _showAll)
              DsCheckboxField.inline(
                key: const Key('report-show-all'),
                label: _showAll ? 'Показати всі' : 'Показати всі (+$n)',
                tooltip:
                    'Показати й звіти модулів, якими організація не '
                    'користується',
                value: _showAll,
                onChanged: (v) => setState(() => _showAll = v),
              ),
            DsCheckboxField.inline(
              key: const Key('report-only-favourites'),
              label: 'Обране (${prefs.favourites.length})',
              value: _onlyFavourites,
              onChanged: (v) => setState(() => _onlyFavourites = v),
            ),
            SizedBox(
              width: 280,
              child: DsSearchField(
                key: const Key('report-search'),
                controller: _search,
                focusNode: _searchFocus,
                list: _table,
                onChanged: (_) => setState(() {}),
                hint: 'Пошук звіту',
              ),
            ),
          ],
          child: AsyncView<List<ReportMeta>>(
            value: info.isLoading && !info.hasValue
                ? const AsyncLoading<List<ReportMeta>>()
                : reports,
            onRetry: () => ref.invalidate(reportsMetaProvider),
            data: (_) {
              return Padding(
                padding: DsPage.body,
                child: DsCard(
                  clipBehavior: Clip.antiAlias,
                  child: DenseTable<ReportEntry>(
                    semanticsId: 'reports',
                    autofocus: true,
                    focusNode: _table,
                    rows: rows,
                    emptyText: _onlyFavourites
                        ? AppCommands.byInput(
                            context,
                            keys:
                                'Обраних звітів немає. Позначте звіт '
                                'зірочкою або '
                                '${AppCommands.hint(const PrimaryActivator(LogicalKeyboardKey.keyD))}.',
                            touch:
                                'Обраних звітів немає. Позначте звіт '
                                'зірочкою.',
                          )
                        : 'Звітів не знайдено',
                    onActivate: (_, e) => context.go(e.location),
                    onSelectionChanged: (i, _) {
                      if (i != _selected) setState(() => _selected = i);
                    },
                    onKey: (event, selected) {
                      if (event is! KeyDownEvent || selected < 0) {
                        return KeyEventResult.ignored;
                      }
                      final e = rows[selected];
                      final hw = HardwareKeyboard.instance;
                      if (event.logicalKey == LogicalKeyboardKey.keyD &&
                          AppCommands.primaryHeld &&
                          e.report != null) {
                        ref
                            .read(reportPrefsProvider.notifier)
                            .toggleFavourite(e.report!.code);
                        return KeyEventResult.handled;
                      }
                      if (event.logicalKey == LogicalKeyboardKey.keyE &&
                          AppCommands.primaryHeld &&
                          hw.isShiftPressed &&
                          e.editLocation != null) {
                        context.go(e.editLocation!);
                        return KeyEventResult.handled;
                      }
                      return KeyEventResult.ignored;
                    },
                    columns: [
                      GridColumn(
                        id: 'report',
                        role: ColumnRole.mark,
                        label: '',
                        title: 'Обране',
                        value: (e) =>
                            e.report != null &&
                                prefs.isFavourite(e.report!.code)
                            ? '★'
                            : '',
                        builder: (context, e) {
                          final r = e.report;
                          if (r == null) {
                            return Icon(e.icon, size: DsSize.iconSm);
                          }
                          final fav = prefs.isFavourite(r.code);
                          // A separate node: merged into the row, the star's
                          // tap would respond to a click anywhere on the row
                          // (with accessibility on, any click would star the
                          // report).
                          return Semantics(
                            container: true,
                            button: true,
                            child: InkWell(
                              key: Key('fav-${r.code}'),
                              onTap: () => ref
                                  .read(reportPrefsProvider.notifier)
                                  .toggleFavourite(r.code),
                              child: Tooltip(
                                message: AppCommands.withKey(
                                  context,
                                  fav
                                      ? 'Вилучити з обраного'
                                      : 'Додати до обраного',
                                  const PrimaryActivator(
                                    LogicalKeyboardKey.keyD,
                                  ),
                                ),
                                child: Icon(
                                  fav ? DsIcons.starred : DsIcons.star,
                                  size: 18,
                                  color: fav
                                      ? Theme.of(context).colorScheme.favourite
                                      : null,
                                ),
                              ),
                            ),
                          );
                        },
                      ),
                      GridColumn(
                        id: 'label',
                        label: 'Звіт',
                        value: (e) => e.label,
                        flex: 4,
                        tooltip: (e) => [
                          e.hint ?? e.label,
                          ?_keysOf(context, e),
                        ].join('\n'),
                      ),
                      GridColumn(
                        id: 'group',
                        label: 'Розділ',
                        value: (e) => e.group,
                        flex: 2,
                      ),
                      if (showCodes)
                        GridColumn(
                          id: 'code',
                          label: 'Код',
                          value: (e) => e.code,
                          flex: 2,
                        ),
                    ],
                  ),
                ),
              );
            },
          ),
        ),
      ),
    );
  }
}

/// Whether the report belongs to a section the organization uses (or is a
/// favourite); if no sections are known, every report counts as used.
bool isUsedReport(ReportMeta r, Set<String> used, ReportPrefs prefs) =>
    used.isEmpty || used.contains(r.code) || prefs.isFavourite(r.code);

/// Number of reports «Показати всі» would add (a drill-only report is
/// never listed).
int hiddenCount(List<ReportMeta> all, Set<String> used, ReportPrefs prefs) =>
    all.where((r) => !r.drillOnly && !isUsedReport(r, used, prefs)).length;

/// What the keys do on row [e] of «Звіти», for keyboard use only: Enter opens,
/// Ctrl+Shift+E sets up, Del marks for deletion (a module's rows say which of
/// these they support).
String? _keysOf(BuildContext context, ReportEntry e) {
  if (e.editLocation == null && e.markDeleted == null) return null;
  final keys = AppCommands.byInput(
    context,
    keys: [
      'Enter — відкрити',
      if (e.editLocation != null)
        '${AppCommands.hint(const PrimaryActivator(LogicalKeyboardKey.keyE, shift: true))} — налаштувати',
      if (e.markDeleted != null)
        '${AppCommands.hint(AppCommands.markDeletion)} — позначити на вилучення',
    ].join(', '),
    touch: '',
  );
  return keys.isEmpty ? null : keys;
}
