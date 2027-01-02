import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/diagnostics/client_diagnostics.dart';
import '../../../core/diagnostics/page_context_state.dart';
import '../../../core/format/file_format.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/models/report_variant.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/providers.dart';
import '../../../core/rpc/rpc_client.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_target/action_target.dart';
import '../../../core/ui/actions/back_menu_anchor/back_menu_anchor.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/ui/file_saver.dart';
import '../../../core/ui/grid_sort.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/pickers/pickers.dart' show documentDisplay;
import '../../../core/ui_prefs.dart';
import '../../../shell/routes.dart';
import '../../analytics/analytics_api.dart' show analyticTypesProvider;
import '../../print/print_actions.dart';
import '../../print/print_button.dart';
import '../param_variants.dart';
import '../report_logic.dart';
import '../report_params.dart';
import '../report_prefs.dart';
import 'report_print.dart';
import '../report_slots.dart';
import '../report_table.dart';
import '../report_variants.dart';
import '../report_xlsx.dart';
import '../../../core/ui/table_selection/table_selection.dart'
    show TableCopyLabels;
import '../variants_api.dart';
import 'report_visits.dart';

/// One level of the drill-down navigation stack.
class ReportFrame {
  ReportFrame({required this.code, required this.params});

  final String code;
  JsonMap params;
  ReportResult? result;
  Object? error;
  bool loading = false;

  /// How long the last forming took; `null`: not formed on this page.
  Duration? took;
  Set<String> collapsed = {};

  /// Number of the last `choice.links.calculate` request; older answers are dropped.
  int linkSeq = 0;

  /// `name=value` pairs of references whose missing name has already been
  /// requested (see `_ensureReprs`), so a failed lookup is not repeated.
  final Set<String> reprAsked = {};

  String title(ReportMeta? meta) =>
      result?.title.isNotEmpty == true ? result!.title : (meta?.label ?? code);
}

/// Generic report viewer: parameter form from `ReportMeta.params`,
/// hierarchical result, drill-down stack with breadcrumbs, CSV export,
/// favourites, saved parameter variants, PDF print forms rendered by the
/// server (Ctrl+P) and a quick on-screen print layout.
class ReportViewerPage extends ConsumerWidget {
  const ReportViewerPage({
    super.key,
    required this.code,
    this.query = const {},
  });

  final String code;

  /// Parameters from the URL (`?account=281&run=1`).
  final Map<String, String> query;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final reports = ref.watch(reportsMetaProvider);
    final org = ref.watch(activeOrganizationProvider);
    if (org.isLoading && !org.hasValue) return const LoadingIndicator();
    return AsyncView<List<ReportMeta>>(
      value: reports,
      onRetry: () => ref.invalidate(reportsMetaProvider),
      data: (all) {
        final meta = all.where((r) => r.code == code).firstOrNull;
        if (meta == null) {
          return PageFrame(
            title: 'Звіт не знайдено',
            child: EmptyState(message: 'Сервер не містить звіту «$code»'),
          );
        }
        final variantId = query['variant'];
        final extensions = reportExtensionsOf(
          ref.watch(activeModulesProvider),
          code,
        );
        if (extensions.variantForms && variantId != null) {
          return _VariantViewer(
            meta: meta,
            all: all,
            variantId: variantId,
            query: query,
          );
        }
        return ReportViewer(
          key: ValueKey('$code?$query'),
          address: '$code?$query',
          rootMeta: meta,
          allReports: all,
          initialParams: initialReportParams(
            meta,
            org: org.value?.id,
            orgName: org.value?.name,
            period: ref.read(workingPeriodProvider),
            query: query,
          ),
          autorun: query['run'] == '1',
          applyDefaultVariant: query.isEmpty,
        );
      },
    );
  }
}

/// A saved variant of a report whose variants bring their own form
/// ([ReportExtension.variantForms], the report builder: `<code> {variant}`):
/// the parameter form is the variant's own (`report.variant.get().params`:
/// period and quick filters), the title is its name.
class _VariantViewer extends ConsumerWidget {
  const _VariantViewer({
    required this.meta,
    required this.all,
    required this.variantId,
    required this.query,
  });

  final ReportMeta meta;
  final List<ReportMeta> all;
  final String variantId;
  final Map<String, String> query;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final variant = ref.watch(variantProvider(variantId));
    final org = ref.watch(activeOrganizationProvider);
    return AsyncView<VariantFull>(
      value: variant,
      onRetry: () => ref.invalidate(variantProvider(variantId)),
      data: (v) {
        final root = ReportMeta(
          code: meta.code,
          label: v.info.name,
          module: meta.module,
          params: v.params,
          printForms: meta.printForms,
          sortable: meta.sortable,
        );
        return ReportViewer(
          key: ValueKey('${meta.code}?$query'),
          address: '${meta.code}?$query',
          rootMeta: meta,
          allReports: all,
          paramsOverride: v.params,
          variant: v.info,
          initialParams: {
            ...initialReportParams(
              root,
              org: org.value?.id,
              orgName: org.value?.name,
              period: ref.read(workingPeriodProvider),
              query: query,
            ),
            'variant': variantId,
          },
          autorun: query['run'] == '1',
        );
      },
    );
  }
}

class ReportViewer extends ConsumerStatefulWidget {
  const ReportViewer({
    super.key,
    required this.address,
    required this.rootMeta,
    required this.allReports,
    required this.initialParams,
    this.autorun = false,
    this.paramsOverride,
    this.variant,
    this.applyDefaultVariant = false,
  });

  /// The report and the parameters of its URL: under it the visit is kept
  /// ([ReportVisits]).
  final String address;

  /// Opened without parameters: the user's default variant applies.
  final bool applyDefaultVariant;

  final ReportMeta rootMeta;
  final List<ReportMeta> allReports;
  final JsonMap initialParams;
  final bool autorun;

  /// Parameters for the root report's form, replacing `ReportMeta.params` (for
  /// a variant with its own form: its period and quick filters).
  final List<FieldMeta>? paramsOverride;

  /// The saved variant the root report shows (a report with
  /// [ReportExtension.variantForms]).
  final VariantInfo? variant;

  @override
  ConsumerState<ReportViewer> createState() => _ReportViewerState();
}

class _ReportViewerState extends ConsumerState<ReportViewer>
    with PrintingState<ReportViewer>, PageContextState<ReportViewer> {
  late final List<ReportFrame> _stack = [
    ReportFrame(code: widget.rootMeta.code, params: {...widget.initialParams}),
  ];
  bool _showParams = true;

  /// Keyboard focus of the result table: it receives the focus whenever a
  /// result is shown (after forming, drill-down and going back), so that
  /// arrows and Enter work without a mouse click.
  final _tableFocus = FocusNode(debugLabel: 'report-table');

  /// Bumped when the parameters are replaced as a whole (a variant is applied),
  /// so the form is rebuilt from the new values (otherwise a focused editor
  /// keeps what is typed in it).
  int _paramsGeneration = 0;

  ReportFrame get _frame => _stack.last;

  /// `ui.prefs` key of report [code]'s sort order.
  static String _sortPref(String code) => UiPrefKeys.sort('report.$code');

  /// The order of the report [code] as the user left it; `null` for a
  /// report that is not sortable (`ReportMeta.sortable == false`).
  GridSort? _sortOf(String code) {
    if (!(_meta(code)?.sortable ?? true)) return null;
    return GridSort.fromJson(
      ref.read(layoutPrefsProvider.notifier).get(_sortPref(code)),
    );
  }

  void _setSort(String code, GridSort? sort) => ref
      .read(layoutPrefsProvider.notifier)
      .set(_sortPref(code), sort?.toJson());

  ReportMeta? _meta(String code) {
    final meta = widget.allReports.where((r) => r.code == code).firstOrNull;
    final override = widget.paramsOverride;
    if (meta == null || override == null || code != widget.rootMeta.code) {
      return meta;
    }
    return ReportMeta(
      code: meta.code,
      label: widget.variant?.name ?? meta.label,
      module: meta.module,
      params: override,
      printForms: meta.printForms,
      sortable: meta.sortable,
    );
  }

  late final ReportVisits _visits = ref.read(reportVisitsProvider);

  @override
  void initState() {
    super.initState();
    if (_visits.of(widget.address, widget.initialParams) case final visit?) {
      // Back in a report formed in this session: as it was left.
      _stack
        ..clear()
        ..addAll([
          for (final l in visit.levels)
            ReportFrame(code: l.code, params: {...l.params}),
        ]);
      if (visit.quick || widget.autorun) unawaited(_run());
      return;
    }
    if (widget.autorun) unawaited(_run());
    if (widget.applyDefaultVariant && widget.variant == null) {
      unawaited(_applyDefault());
    }
  }

  /// Keeps the levels formed so far for the way back ([ReportVisits]).
  void _keepVisit() => _visits.keep(
    widget.address,
    ReportVisit(
      opened: widget.initialParams,
      levels: [
        for (final f in _stack) (code: f.code, params: {...f.params}),
      ],
      quick: (_frame.took ?? Duration.zero) <= ReportVisit.quickTime,
    ),
  );

  /// The session's organization arrived or changed after the viewer was built
  /// (a reconnect after a server restart, a reload while the organization list
  /// loads, the organization switcher). The root report takes it, with its
  /// name, unless the user chose another organization in the form. Without
  /// this, the «Організація» field would stay empty while the report is formed
  /// for the session's organization.
  @override
  void didUpdateWidget(ReportViewer old) {
    super.didUpdateWidget(old);
    const key = 'org', repr = r'org$';
    final org = widget.initialParams[key];
    final name = widget.initialParams[repr];
    if (org == null) return;
    final root = _stack.first;
    final current = root.params[key];
    final wasSession = current == null || current == old.initialParams[key];
    if (!wasSession) return;
    final renamed =
        current == org &&
        (root.params[repr]?.toString() ?? '').isEmpty &&
        name != null;
    if (current == org && !renamed) return;
    setState(() {
      if (current != null && current != org) {
        // Another organization: the result and the drill-downs of the
        // previous one go away; the report is formed again.
        _stack.removeRange(1, _stack.length);
        root.result = null;
        root.error = null;
      }
      root.params[key] = org;
      if (name != null) {
        root.params[repr] = name;
      } else {
        root.params.remove(repr);
      }
    });
  }

  /// The report and its parameters: for a bug report and the screen context
  /// of the modules.
  @override
  PageContext get pageContext {
    final frame = _frame;
    return PageContext(
      kind: 'report',
      title: _meta(frame.code)?.label ?? frame.code,
      data: {
        'code': frame.code,
        'params': frame.params,
        'drillDepth': _stack.length - 1,
        'formed': frame.result != null,
        if (frame.error case final error?) 'error': describeError(error),
      },
    );
  }

  @override
  void dispose() {
    _tableFocus.dispose();
    super.dispose();
  }

  /// Moves the focus to the result table once it is laid out.
  void _focusTable() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _frame.result != null) _tableFocus.requestFocus();
    });
  }

  /// A phone, upright or sideways (the window of a phone,
  /// `CompactWindow`, as of the forms).
  bool get _phoneWindow => CompactWindow.of(context);

  Future<void> _run([ReportFrame? target]) async {
    final frame = target ?? _frame;
    setState(() {
      frame.loading = true;
      frame.error = null;
    });
    final time = Stopwatch()..start();
    try {
      final params = {
        for (final e in frame.params.entries)
          if (!e.key.endsWith(r'$')) e.key: e.value,
      };
      final result = await ref.read(apiProvider).reportRun(frame.code, params);
      if (!mounted) return;
      setState(() {
        frame.result = result;
        frame.loading = false;
        frame.took = time.elapsed;
        frame.collapsed = {};
        // On a phone, upright or sideways, the formed report takes the screen
        // and the parameters collapse.
        if (_phoneWindow) _showParams = false;
      });
      if (identical(frame, _frame)) {
        _keepVisit();
        _focusTable();
      }
    } on Object catch (e) {
      if (!mounted) return;
      setState(() {
        frame.error = e;
        frame.loading = false;
      });
    }
  }

  void _drill(DrillTarget target) {
    switch (target) {
      case ReportDrill():
        final params = drillParams(_frame.params, target);
        // The editors show the defaults the server applies (`periodicity`
        // «Без періодів»), not an empty «—».
        for (final p in _meta(target.code)?.params ?? const <FieldMeta>[]) {
          if (p.defaultValue != null && !params.containsKey(p.name)) {
            params[p.name] = p.defaultValue;
          }
        }
        final frame = ReportFrame(code: target.code, params: params);
        setState(() => _stack.add(frame));
        unawaited(_run(frame));
      case DocumentDrill(:final id):
        unawaited(context.push(AppRoutes.document(id)));
      case CatalogDrill(:final type, :final id):
        unawaited(context.push(AppRoutes.catalogItem(type, id)));
      // A report row drops it (`ReportRow.fromJson`): a diagnostic link.
      case PolicyDrill(:final option):
        unawaited(context.push(AppRoutes.accountingPolicyOption(option)));
    }
  }

  void _popTo(int index) {
    if (index < 0 || index >= _stack.length - 1) return;
    setState(() => _stack.removeRange(index + 1, _stack.length));
    _keepVisit();
    // A level that came back with the visit has no rows yet.
    if (_frame.result == null && !_frame.loading) unawaited(_run());
    _focusTable();
  }

  void _toggle(String path) {
    setState(() {
      if (!_frame.collapsed.remove(path)) _frame.collapsed.add(path);
    });
  }

  /// The formed [result] has rows with nested ones: «Розгорнути все» and
  /// «Згорнути все» are shown only then.
  static bool _hierarchy(ReportResult? result) =>
      result != null && hasExpandableRows(result.rows);

  void _expandAll() => setState(() => _frame.collapsed = {});

  void _collapseAll() {
    final r = _frame.result;
    if (r == null) return;
    setState(() => _frame.collapsed = expandablePaths(r.rows));
  }

  /// «CSV»: the table as it is sorted on the screen, saved as a file.
  Future<String?> _exportCsv() async {
    final r = _frame.result;
    if (r == null) return null;
    return saveTextFile(
      csvFileName(_frame.code, _frame.params),
      reportToCsv(r, sort: _sortOf(_frame.code)),
      mimeType: FileFormat.csv.mimeType,
    );
  }

  /// «XLSX» (every report): `print.reportXlsx` with the parameters the report
  /// was formed with, in on-screen order (like the CSV and the print), saved as
  /// a file.
  Future<String?> _exportXlsx() async {
    final frame = _frame;
    final result = frame.result;
    if (result == null) return null;
    final file = await reportXlsx(
      ref.read(rpcProvider),
      frame.code,
      frame.params,
      rowOrder: screenRowOrder(result, _sortOf(frame.code)),
    );
    // If the page has gone in the meantime, it reads none of its state.
    if (!mounted) return null;
    return ref.read(bytesSaverProvider)(
      file.fileName,
      file.bytes,
      mimeType: xlsxContentType,
    );
  }

  /// The page's «Копіювати таблицю» (under «PDF ▾» on a desktop, «⋮» on a
  /// phone): copies the table as the screen shows it (its order, groups folded
  /// or not) with the headers and «Разом». It is the same as the entry in a
  /// cell's menu, without having to find a row first.
  Future<String?> _copyTable() async {
    final frame = _frame;
    final result = frame.result;
    if (result == null) return null;
    final sortable = _meta(frame.code)?.sortable ?? true;
    await copyReportTable(
      context,
      result,
      visibleRows(
        result.rows,
        frame.collapsed,
        sort: sortable ? _sortOf(frame.code) : null,
        columns: result.columns,
      ),
    );
    return null;
  }

  /// «Копіювати таблицю» in the desktop's «PDF ▾», before «Друк таблиці з
  /// екрана…»: the same [_copyTable] as the phone's «⋮» entry. The table keys
  /// that do the same are shown after the label, in the colour of the «Зберегти
  /// PDF» key in that menu (a finger has none).
  Widget _copyTableItem({required bool enabled}) {
    final keys = TableCopyLabels.copyTableKeys(context);
    return withSemanticsId(
      'action:copyTable',
      MenuItemButton(
        key: const Key('report-copy-table'),
        leadingIcon: const Icon(TableCopyLabels.tableIcon),
        trailingIcon: keys == null
            ? null
            : Text(
                keys,
                key: const Key('report-copy-table-keys'),
                style: TextStyle(
                  color: Theme.of(context).colorScheme.onSurfaceVariant,
                ),
              ),
        onPressed: enabled ? () => unawaited(_copyTable()) : null,
        child: const Text(TableCopyLabels.copyTableLabel),
      ),
    );
  }

  /// The actions of the title bar: the exports of the formed report, the
  /// copying of the table («PDF ▾» of a desktop, «⋮» of a phone) and
  /// «Сформувати» (Ctrl+Enter).
  List<AppAction> _actions(ReportFrame frame) {
    const notFormed = 'Спершу сформуйте звіт';
    final formed = frame.result != null;
    return [
      AppAction(
        id: 'copyTable',
        label: TableCopyLabels.copyTable(context),
        icon: TableCopyLabels.tableIcon,
        enabled: formed,
        disabledReason: notFormed,
        run: _copyTable,
      ),
      AppAction(
        id: 'exportCsv',
        label: FileFormat.csv.label,
        icon: DsIcons.download,
        enabled: formed,
        disabledReason: notFormed,
        run: _exportCsv,
      ),
      AppAction(
        id: 'exportXlsx',
        label: 'XLSX',
        icon: DsIcons.table,
        enabled: formed,
        disabledReason: notFormed,
        run: _exportXlsx,
      ),
      AppAction(
        id: 'run',
        label: 'Сформувати',
        icon: DsIcons.play,
        shortcut: AppCommands.submit,
        primary: true,
        enabled: !frame.loading,
        run: () async {
          await _run();
          return null;
        },
      ),
    ];
  }

  /// The modules' extensions for the report of the shown frame (a running
  /// client's modules do not change).
  ReportExtensions get _extensions =>
      reportExtensionsOf(ref.read(activeModulesProvider), _frame.code);

  /// The modules' buttons for the bar ([ReportExtension.buttons]).
  List<ReportViewerButton> _buttons() => _extensions.buttons(
    ReportViewContext(
      context: context,
      ref: ref,
      report: _frame.code,
      variant: widget.variant,
      atRoot: _stack.length == 1,
    ),
  );

  /// Hidden parameters of the report [code] that are not filters to show as
  /// chips (the spec, the variant, the key of a cell:
  /// [ReportExtension.hiddenParams]).
  Set<String> _techParams(String code) =>
      reportExtensionsOf(ref.read(activeModulesProvider), code).hiddenParams;

  /// The documents opened by the other cells in [cell]'s row, each once and
  /// excluding the one [cell] itself opens: a stock card row leads to its
  /// document from five cells.
  static List<String> _rowDocuments(ReportCellRef cell) {
    final own = switch (cell.drill) {
      DocumentDrill(:final id) => id,
      _ => null,
    };
    return {
      for (final d in cell.row.drill.values)
        if (d is DocumentDrill && d.id != own) d.id,
    }.toList();
  }

  /// The menu of a cell (right button, Shift+F10): drill down, the entries
  /// of modules («Розшифрувати за…» of the builder), open the document,
  /// copy the value.
  Future<void> _cellMenu(ReportCellRef cell) async {
    final drill = cell.drill;
    final extra = _extensions.cellOptions(
      ReportCellContext(context: context, ref: ref, cell: cell),
    );
    final action = await showAppDialog<String>(
      context,
      builder: (_) => DrillMenuDialog<String>(
        key: const Key('report-cell-menu'),
        title: cell.column.label.isEmpty ? 'Клітинка' : cell.column.label,
        options: [
          if (drill != null)
            DrillMenuOption(
              key: const Key('cell-menu-drill'),
              value: 'drill',
              label: switch (drill) {
                DocumentDrill() => 'Відкрити документ',
                CatalogDrill() => 'Відкрити елемент довідника',
                ReportDrill() => 'Розшифрувати',
                PolicyDrill() => 'Відкрити облікову політику',
              },
              icon: DsIcons.docSearch,
            ),
          for (final (i, o) in extra.indexed)
            DrillMenuOption(
              key: Key('cell-menu-${o.id}'),
              value: 'option:$i',
              label: o.label,
              icon: o.icon,
            ),
          for (final id in _rowDocuments(cell))
            DrillMenuOption(
              key: Key('cell-menu-doc-$id'),
              value: 'doc:$id',
              label: 'Відкрити документ рядка',
              icon: DsIcons.doc,
            ),
          // Copies from the table: the range or the cell.
          DrillMenuOption(
            key: const Key('cell-menu-copy'),
            value: 'copy',
            label: TableCopyLabels.copy(context),
            icon: DsIcons.copy,
          ),
          DrillMenuOption(
            key: const Key('cell-menu-copy-headers'),
            value: 'copyHeaders',
            label: TableCopyLabels.copyWithHeaders(context),
            icon: DsIcons.rows,
          ),
          const DrillMenuOption(
            key: Key('cell-menu-copy-row'),
            value: 'copyRow',
            label: TableCopyLabels.copyRow,
            icon: DsIcons.copy,
          ),
          DrillMenuOption(
            key: const Key('cell-menu-copy-table'),
            value: 'copyTable',
            label: TableCopyLabels.copyTable(context),
            icon: TableCopyLabels.tableIcon,
          ),
        ],
      ),
    );
    if (action == null || !mounted) return;
    switch (action) {
      case 'drill':
        _drill(drill!);
      case 'copy':
        cell.copy.copy();
      case 'copyHeaders':
        cell.copy.copyWithHeaders();
      case 'copyRow':
        cell.copy.copyRow();
      case 'copyTable':
        cell.copy.copyTable();
      default:
        if (action.startsWith('doc:')) {
          _drill(DocumentDrill(id: action.substring(4)));
        } else if (action.startsWith('option:')) {
          await _openOption(extra[int.parse(action.substring(7))]);
        }
    }
  }

  /// An entry of a module in the menu of a cell: the frame it names, with
  /// the parameters of the current one under it.
  Future<void> _openOption(ReportCellOption option) async {
    final target = await option.open();
    if (target == null || !mounted) return;
    final params = drillParams(_frame.params, target);
    final frame = ReportFrame(code: target.code, params: params);
    setState(() => _stack.add(frame));
    unawaited(_run(frame));
  }

  // --- favourites and variants -------------------------------------------

  void _toggleFavourite() {
    final code = _frame.code;
    final notifier = ref.read(reportPrefsProvider.notifier);
    final wasFavourite = ref.read(reportPrefsProvider).isFavourite(code);
    notifier.toggleFavourite(code);
    showInfoSnack(
      context,
      wasFavourite ? 'Звіт вилучено з обраного' : 'Звіт додано до обраного',
    );
  }

  Future<void> _saveVariant() async {
    final code = _frame.code;
    final current = await ref.read(paramVariantsProvider(code).future);
    if (!mounted) return;
    final existing = [for (final v in current.items) v.name];
    final answer = await showSaveVariantDialog(context, existing: existing);
    if (answer == null || !mounted) return;
    final (name, withInterval) = answer;
    try {
      await ParamVariantsActions(ref, code).save(
        current,
        ReportVariant(
          name: name,
          withInterval: withInterval,
          params: variantParams(_frame.params, withInterval: withInterval),
        ),
      );
      if (mounted) showInfoSnack(context, 'Варіант «$name» збережено');
    } on Object catch (e) {
      if (mounted) showErrorSnack(context, e);
    }
  }

  Future<void> _applyVariant(ParamVariant v) async {
    final ReportVariant variant;
    try {
      variant = await ParamVariantsActions(ref, _frame.code).load(v);
    } on Object catch (e) {
      if (mounted) showErrorSnack(context, e);
      return;
    }
    if (!mounted) return;
    setState(() {
      _frame.params = applyVariant(_frame.params, variant);
      _paramsGeneration++;
    });
    unawaited(_run());
  }

  /// A report opened without parameters takes the user's default variant
  /// (`report.variant.setDefault`).
  Future<void> _applyDefault() async {
    final code = _frame.code;
    try {
      final all = await ref.read(paramVariantsProvider(code).future);
      final v = all.defaultVariant;
      if (v == null || !mounted || _stack.length != 1) return;
      final variant = await ParamVariantsActions(ref, code).load(v);
      if (!mounted || _stack.length != 1) return;
      setState(() {
        _frame.params = applyVariant(_frame.params, variant);
        _paramsGeneration++;
      });
      showInfoSnack(context, 'Застосовано типовий варіант «${v.name}»');
    } on Object {
      return; // the defaults of the report stay
    }
  }

  // --- printing ------------------------------------------------------------

  /// The current report's PDF, built by the server with the parameters it was
  /// formed with ([form] `null`: the report's default form). Without server
  /// print forms, Ctrl+P falls back to the on-screen layout.
  Future<void> _printPdf([PrintFormMeta? form]) async {
    final frame = _frame;
    if (frame.result == null) return;
    if (_meta(frame.code)?.printForms.isEmpty ?? true) {
      await _print();
      return;
    }
    await printTarget(
      ReportPrint(
        frame.code,
        frame.params,
        form: form?.code,
        language: form?.language,
      ),
    );
  }

  /// Ctrl+Alt+P (web): the default PDF form of the formed report saved as
  /// a file under its name; a report without server print forms has no
  /// PDF to save.
  void _savePdf() {
    final frame = _frame;
    if (frame.result == null) return;
    if (_meta(frame.code)?.printForms.isEmpty ?? true) return;
    unawaited(PrintIntent.saving(() => _printPdf()));
  }

  /// Paper-like preview of the table as it is on screen (collapsed groups
  /// stay collapsed), printed by the browser.
  Future<void> _print() async {
    final frame = _frame;
    final result = frame.result;
    if (result == null) return;
    final meta = _meta(frame.code);
    final orgName =
        frame.params[r'org$']?.toString() ??
        ref.read(activeOrganizationProvider).value?.name;
    await showPrintPreview(
      context,
      fileName: htmlFileName(frame.code, frame.params),
      doc: PrintDocument(
        result: result,
        title: frame.title(meta),
        orgName: orgName,
        params: printableParams(meta, frame.params),
        generatedAt: DateTime.now(),
        landscape: prefersLandscape(result),
        collapsed: {...frame.collapsed},
        sort: _sortOf(frame.code),
      ),
    );
  }

  void _back() {
    if (_stack.length > 1) {
      _popTo(_stack.length - 2);
    } else if (context.canPop()) {
      context.pop();
    } else {
      context.go(AppRoutes.reports);
    }
  }

  @override
  Widget build(BuildContext context) {
    final frame = _frame;
    final meta = _meta(frame.code);
    final result = frame.result;
    final buttons = _buttons();
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.f5): () => unawaited(_run()),
        const SingleActivator(LogicalKeyboardKey.backspace, alt: true): _back,
        const SingleActivator(LogicalKeyboardKey.arrowLeft, alt: true): _back,
        const SingleActivator(LogicalKeyboardKey.escape): _back,
        PrintButton.shortcut: () {
          if (_frame.result != null) unawaited(_printPdf());
        },
        // The web: the default PDF form saved as a file under its name (the
        // menu «Друк ▾» has the entry).
        if (offerPdfSave) PrintButton.saveShortcut: _savePdf,
        for (final b in buttons) ?b.shortcut: b.run,
      },
      child: ActionHost(
        actions: _actions(frame),
        child: Focus(
          autofocus: true,
          child: PageFrame(
            title: meta?.label ?? frame.code,
            // A parameter form: Tab moves through the parameters, then the
            // table and «Сформувати»; the bar has its own keys. After a choice
            // in the last parameter, focus stays on the page (the table or
            // «Сформувати»), not past its end.
            fieldsFirst: true,
            subtitle: result?.subtitle.isNotEmpty == true
                ? result!.subtitle
                : null,
            // «←» of the frame: back through the drill-down first, then to
            // the page under the report or the list of reports.
            onBack: _back,
            actions: DsBreakpoint.isPhone(MediaQuery.sizeOf(context).width)
                ? _phoneBar(frame, meta, buttons)
                : [
                    _favouriteButton(frame.code),
                    _variantsMenu(frame.code),
                    ToolbarIconButton(
                      key: const Key('report-params-toggle'),
                      tooltip: _showParams
                          ? 'Сховати параметри'
                          : 'Показати параметри',
                      icon: DsIcons.sliders,
                      onPressed: () =>
                          setState(() => _showParams = !_showParams),
                    ),
                    // Only for a hierarchy: a flat result has nothing to
                    // collapse.
                    if (_hierarchy(result)) ...[
                      ToolbarIconButton(
                        key: const Key('report-expand-all'),
                        tooltip: 'Розгорнути все',
                        icon: DsIcons.expandAll,
                        onPressed: _expandAll,
                      ),
                      ToolbarIconButton(
                        key: const Key('report-collapse-all'),
                        tooltip: 'Згорнути все',
                        icon: DsIcons.collapseAll,
                        onPressed: _collapseAll,
                      ),
                    ],
                    for (final b in buttons)
                      if (b.shown)
                        ToolbarIconButton(
                          key: Key('report-${b.id}'),
                          // The button's key, as the host states it; a finger
                          // has no keys (this applies to any module's button).
                          tooltip: AppCommands.withKey(
                            context,
                            b.tooltip,
                            b.shortcut,
                          ),
                          onPressed: b.run,
                          icon: b.icon,
                        ),
                    const ActionButtons(only: ['exportCsv', 'exportXlsx']),
                    // The host's «⋮» after «PDF» holds the actions that no
                    // button shows (none at present); an empty one takes no
                    // room.
                    Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        // On a desktop «Копіювати таблицю» is an entry of «PDF
                        // ▾», because a separate «⋮» in the bar would wrap a
                        // report's title at 1280 px.
                        ActionTarget(
                          ids: const {'copyTable'},
                          child: PrintButton(
                            key: const Key('report-pdf'),
                            idPrefix: 'report-pdf',
                            label: 'PDF',
                            icon: DsIcons.docDown,
                            forms: meta?.printForms ?? const [],
                            enabled: result != null,
                            busy: printing,
                            onPrint: (f) => unawaited(_printPdf(f)),
                            extraItems: [
                              _copyTableItem(enabled: result != null),
                              MenuItemButton(
                                key: const Key('report-print'),
                                leadingIcon: const Icon(DsIcons.print),
                                onPressed: result == null
                                    ? null
                                    : () => unawaited(_print()),
                                child: const Text('Друк таблиці з екрана…'),
                              ),
                            ],
                          ),
                        ),
                        const ActionMoreButton(),
                      ],
                    ),
                    const ActionButtons(only: ['run']),
                  ],
            child: LayoutBuilder(
              builder: (context, box) => Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (_stack.length > 1) _breadcrumbs(context),
                  // In a low window (a phone on its side) tall parameters
                  // scroll, so the table keeps its header, a row and «Разом».
                  if (_showParams && meta != null && meta.params.isNotEmpty)
                    ConstrainedBox(
                      constraints: BoxConstraints(
                        maxHeight: math.max(
                          0,
                          box.maxHeight - _leastResult(context),
                        ),
                      ),
                      child: SingleChildScrollView(
                        child: _paramsForm(context, frame, meta),
                      ),
                    ),
                  BusyBar(busy: frame.loading),
                  Expanded(child: _resultView(context, frame)),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// The phone bar ([DsBreakpoint.isPhone]): the parameters, «Варіанти»,
  /// «Сформувати» and «⋮» with the rest (the favourite, group folding, the
  /// modules' buttons ([ReportExtension.buttons], whichever module adds them),
  /// the exports and the print), each with its button's key and identifier.
  List<Widget> _phoneBar(
    ReportFrame frame,
    ReportMeta? meta,
    List<ReportViewerButton> buttons,
  ) {
    Widget entry(
      String id,
      String label,
      IconData icon,
      VoidCallback? onPressed,
    ) => withSemanticsId(
      'action:report-$id',
      MenuItemButton(
        key: Key('report-more-$id'),
        leadingIcon: Icon(icon),
        onPressed: onPressed,
        child: Text(label),
      ),
    );
    final forms = PrintButton.entriesOf(meta?.printForms ?? const []);
    return [
      ToolbarIconButton(
        key: const Key('report-params-toggle'),
        tooltip: _showParams ? 'Сховати параметри' : 'Показати параметри',
        icon: DsIcons.sliders,
        onPressed: () => setState(() => _showParams = !_showParams),
      ),
      _variantsMenu(frame.code),
      const ActionButtons(only: ['run']),
      // Under the action host: the exports run through it and the menu is their
      // target; the host's «⋮» sits beside it in one child.
      Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          const ActionMoreButton(),
          Builder(
            builder: (context) =>
                _phoneMore(context, entry, frame, forms, buttons),
          ),
        ],
      ),
    ];
  }

  Widget _phoneMore(
    BuildContext context,
    Widget Function(String, String, IconData, VoidCallback?) entry,
    ReportFrame frame,
    List<PrintFormMeta> forms,
    List<ReportViewerButton> buttons,
  ) {
    final result = frame.result;
    final favourite = ref.watch(
      reportPrefsProvider.select((p) => p.isFavourite(frame.code)),
    );
    final host = ActionHost.of(context);
    AppAction? action(String id) =>
        host.actions.where((a) => a.id == id).firstOrNull;
    return ActionTarget(
      ids: const {'copyTable', 'exportCsv', 'exportXlsx'},
      child: BackMenuAnchor(
        menuChildren: [
          entry(
            'favourite',
            favourite ? 'Вилучити з обраного' : 'Додати до обраного',
            favourite ? DsIcons.starred : DsIcons.star,
            _toggleFavourite,
          ),
          if (_hierarchy(result)) ...[
            entry(
              'expand-all',
              'Розгорнути все',
              DsIcons.expandAll,
              _expandAll,
            ),
            entry(
              'collapse-all',
              'Згорнути все',
              DsIcons.collapseAll,
              _collapseAll,
            ),
          ],
          for (final b in buttons)
            if (b.shown)
              entry(
                b.id,
                AppCommands.withKey(context, b.tooltip, b.shortcut),
                b.icon,
                b.run,
              ),
          const Divider(),
          for (final id in ['copyTable', 'exportCsv', 'exportXlsx'])
            if (action(id) case final a?)
              withSemanticsId(
                'action:$id',
                MenuItemButton(
                  key: Key('report-more-$id'),
                  leadingIcon: Icon(a.icon),
                  onPressed: a.enabled && !host.busy
                      ? () => unawaited(host.run(id))
                      : null,
                  child: KeyLabel(AppCommands.labelOf(context, a)),
                ),
              ),
          // Lists the forms one by one, because a phone window has no room for
          // a submenu beside the menu.
          for (final f in forms)
            entry(
              'pdf-form-${f.code}-${f.language}',
              'PDF: ${PrintButton.entryLabel(f)}',
              DsIcons.docDown,
              result == null || printing ? null : () => unawaited(_printPdf(f)),
            ),
          entry(
            'print',
            'Друк таблиці з екрана…',
            DsIcons.print,
            result == null ? null : () => unawaited(_print()),
          ),
        ],
        builder: (context, controller, _) => ToolbarIconButton(
          key: const Key('report-more'),
          tooltip: 'Інші дії',
          icon: DsIcons.moreVertical,
          onPressed: () =>
              controller.isOpen ? controller.close() : controller.open(),
        ),
      ),
    );
  }

  Widget _favouriteButton(String code) {
    final favourite = ref.watch(
      reportPrefsProvider.select((p) => p.isFavourite(code)),
    );
    return ToolbarIconButton(
      key: const Key('report-favourite'),
      tooltip: favourite ? 'Вилучити з обраного' : 'Додати до обраного',
      onPressed: _toggleFavourite,
      icon: favourite ? DsIcons.starred : DsIcons.star,
      color: favourite ? Theme.of(context).colorScheme.favourite : null,
    );
  }

  Widget _variantsMenu(String code) {
    final variants =
        ref.watch(paramVariantsProvider(code)).value?.items ??
        const <ParamVariant>[];
    return withSemanticsId(
      'action:report-variants',
      _variantsButton(code, variants),
    );
  }

  List<PopupMenuEntry<VoidCallback>> _variantEntries(
    String code,
    List<ParamVariant> variants,
  ) => [
    for (final v in variants)
      PopupMenuItem(
        key: Key('variant-${v.name}'),
        value: () => unawaited(_applyVariant(v)),
        child: ListTile(
          contentPadding: EdgeInsets.zero,
          leading: Icon(
            v.isDefault ? DsIcons.pinned : DsIcons.bookmark,
            size: 18,
          ),
          title: Text(v.name),
          subtitle: v.isDefault
              ? const Text('типовий')
              : (v.withInterval ? const Text('з періодом') : null),
        ),
      ),
    if (variants.isNotEmpty) const PopupMenuDivider(),
    PopupMenuItem(
      key: const Key('variant-save'),
      value: () => unawaited(_saveVariant()),
      child: const ListTile(
        contentPadding: EdgeInsets.zero,
        leading: Icon(DsIcons.bookmarkAdd, size: 18),
        title: Text('Зберегти поточні параметри…'),
      ),
    ),
    PopupMenuItem(
      key: const Key('variant-manage'),
      enabled: variants.isNotEmpty,
      value: () => unawaited(showManageVariantsDialog(context, code: code)),
      child: const ListTile(
        contentPadding: EdgeInsets.zero,
        leading: Icon(DsIcons.bookmarks, size: 18),
        title: Text('Керувати варіантами…'),
      ),
    ),
  ];

  Widget _variantsButton(String code, List<ParamVariant> variants) {
    return PopupMenuButton<VoidCallback>(
      key: const Key('report-variants'),
      tooltip: 'Варіанти параметрів',
      onSelected: (action) => action(),
      // The keyboard walks the menu opened by a click too.
      itemBuilder: (context) => [
        ArrowMenu(entries: _variantEntries(code, variants)),
      ],
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            const Icon(DsIcons.bookmarks, size: 18),
            const SizedBox(width: 4),
            Text(
              variants.isEmpty ? 'Варіанти' : 'Варіанти (${variants.length})',
            ),
            const Icon(DsIcons.caretDown, size: 18),
          ],
        ),
      ),
    );
  }

  Widget _breadcrumbs(BuildContext context) {
    return Container(
      key: const Key('report-breadcrumbs'),
      padding: const EdgeInsets.symmetric(
        horizontal: DsPage.gutter,
        vertical: DsSpace.xs,
      ),
      color: Theme.of(context).colorScheme.surfaceContainerLow,
      child: Wrap(
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          for (var i = 0; i < _stack.length; i++) ...[
            if (i > 0) const Icon(DsIcons.chevronRight, size: 16),
            // `status:report-crumb`: the report shown; `action:crumb-<i>`:
            // back to the report it was opened from.
            if (i == _stack.length - 1)
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                child: withSemanticsId(
                  'status:report-crumb',
                  Text(
                    _crumbLabel(_stack[i]),
                    style: const TextStyle(fontWeight: DsFontWeight.strong),
                  ),
                ),
              )
            else
              keyedAction(
                TextButton(
                  key: Key('crumb-$i'),
                  onPressed: () => _popTo(i),
                  child: Text(_crumbLabel(_stack[i])),
                ),
              ),
          ],
        ],
      ),
    );
  }

  /// A crumb names the report, its account and the values it is filtered
  /// by (a drill-down of «Регістри накопичення»: «… : Основний склад»), so
  /// that two levels of the same report are told apart.
  String _crumbLabel(ReportFrame f) {
    final meta = _meta(f.code);
    var label = f.title(meta);
    final account = f.params['account']?.toString();
    if (account != null && !label.contains(account)) label = '$label: $account';
    final techParams = _techParams(f.code);
    final filters = meta == null
        ? const <HiddenFilter>[]
        : [
            for (final x in hiddenFilters(meta.params, f.params))
              if (!techParams.contains(x.name)) x,
          ];
    if (filters.isNotEmpty) {
      label = '$label: ${filters.map((x) => x.value).join(', ')}';
    }
    return label;
  }

  /// Sets parameter [name] of [frame] (and its representation) as the
  /// editor reported it; a committed change asks the server which
  /// dependent parameters to clear or fill.
  void _setParam(
    ReportFrame frame,
    ReportMeta meta,
    FieldMeta p,
    Object? value,
    String? repr, {
    required bool commit,
  }) {
    final previous = frame.params[p.name];
    setState(() {
      if (value == null) {
        frame.params.remove(p.name);
      } else {
        frame.params[p.name] = value;
      }
      // A name the parameter already carries is updated to the new value (an
      // account of a saved variant), as in a catalog card.
      if (p.kind.hasRepresentation || frame.params.containsKey(p.reprKey)) {
        frame.params[p.reprKey] = repr;
      }
    });
    if (commit && previous != value) unawaited(_link(frame, meta, p.name));
  }

  void _clearParams(ReportFrame frame, Iterable<String> names) {
    for (final n in names) {
      if (!frame.params.containsKey(n) && !frame.params.containsKey('$n\$')) {
        continue;
      }
      frame.params
        ..remove(n)
        ..remove('$n\$');
    }
  }

  /// Calls `choice.links.calculate` after [changed] changes: the server clears
  /// parameters that no longer match and fills those with a single candidate;
  /// its notices are shown in a snack bar. A register's groupings follow the
  /// register on the client. With an older server, the client clears the
  /// dependent parameters itself.
  Future<void> _link(ReportFrame frame, ReportMeta meta, String changed) async {
    setState(() => _clearParams(frame, localDependents(meta.params, changed)));
    final seq = ++frame.linkSeq;
    ChoiceLinks links;
    try {
      links = await ref.read(apiProvider).choiceLinks(
        reportChoiceRequest(frame.code, changed, frame.params),
        [changed],
      );
    } on Object catch (e) {
      if (!mounted || seq != frame.linkSeq) return;
      // No `choice.links.calculate` (older server) or it failed: the structural
      // dependents (subconto of an account) must not keep stale values.
      setState(
        () => _clearParams(
          frame,
          localDependents(meta.params, changed, structural: true),
        ),
      );
      if (e is RpcException && e.code != RpcErrorCode.methodNotFound) {
        showErrorSnack(context, e);
      }
      return;
    }
    if (!mounted || seq != frame.linkSeq) return;
    setState(() {
      for (final c in links.changes) {
        if (c.path == changed) continue;
        if (c.value == null) {
          _clearParams(frame, [c.path]);
        } else {
          frame.params[c.path] = c.value;
          if (c.repr != null) frame.params['${c.path}\$'] = c.repr;
        }
      }
    });
    if (links.notices.isNotEmpty) {
      showInfoSnack(context, links.notices.map((n) => n.message).join('\n'));
    }
  }

  /// Fetches names for references set without one: a drill-down or a link from
  /// another screen (a document's postings panel) passes only the ids of
  /// `sub1…sub3`, `document`, `org`. The editor would show the raw id, so the
  /// name is read once from `catalog.get` / `doc.get`.
  void _ensureReprs(ReportFrame frame, List<FieldMeta> fields) {
    for (final f in fields) {
      if (f.kind != FieldKind.ref) continue;
      final id = frame.params[f.name]?.toString();
      final type = f.refType;
      if (id == null || id.isEmpty || type == null) continue;
      final repr = frame.params[f.reprKey]?.toString();
      if (repr != null && repr.isNotEmpty) continue;
      if (!frame.reprAsked.add('${f.name}=$id')) continue;
      unawaited(_fetchRepr(frame, f, type, id));
    }
  }

  Future<void> _fetchRepr(
    ReportFrame frame,
    FieldMeta f,
    String type,
    String id,
  ) async {
    final api = ref.read(apiProvider);
    String? name;
    try {
      if (f.isDocumentRef) {
        final doc = await api.docGet(id);
        if (!mounted) return;
        final types = await ref.read(documentTypesProvider.future);
        final label =
            types.where((t) => t.code == doc.type).firstOrNull?.label ??
            doc.type;
        name = documentDisplay(label, doc.number ?? '', doc.date);
      } else {
        name = (await api.catalogGet(type, id)).display;
      }
    } on Object {
      return; // The id stays visible; forming the report still works.
    }
    if (!mounted || frame.params[f.name]?.toString() != id) return;
    setState(() => frame.params[f.reprKey] = name);
  }

  /// The analytic types of the report's organization on the report date
  /// (`analytics.field.list`), for a report with an analytic-types field (the
  /// trial balance detail by the analytics of a posting, «Вид аналітики» of
  /// «Картка аналітики»); none while they load or for any other report.
  List<AnalyticsField> _orgAnalyticFields(
    ReportMeta meta,
    JsonMap params,
    String? activeOrg,
  ) {
    if (!meta.params.any((p) => p.analyticTypes)) return const [];
    final org = params['org']?.toString() ?? activeOrg;
    if (org == null || org.isEmpty) return const [];
    final asked = (params['to'] ?? params['date'])?.toString() ?? '';
    final String date = asked.isNotEmpty
        ? asked
        : ref.watch(businessTodayProvider);
    return ref
            .watch(
              analyticsFieldsProvider((org: org, date: date, docType: null)),
            )
            .value ??
        const [];
  }

  /// All analytics types in the database, code → name, for a report with an
  /// analytic-types field: supplies the name of a type the organization does
  /// not keep on the report date (opened from the card of its value); none
  /// while they load or for any other report.
  Map<String, String> _analyticTypeNames(ReportMeta meta) {
    if (!meta.params.any((p) => p.analyticTypes)) return const {};
    return {
      for (final t
          in ref.watch(analyticTypesProvider).value ?? const <CatalogItem>[])
        t.code: t.display,
    };
  }

  Widget _paramsForm(BuildContext context, ReportFrame frame, ReportMeta meta) {
    final org = ref.watch(activeOrgIdProvider);
    final dependent = meta.params.any(
      (p) => p.isDependent || p.subcontoKindsOf != null,
    );
    final registers = meta.params.any((p) => p.dimOf != null)
        ? (ref.watch(registersMetaProvider).value ??
              const <String, RegisterMeta>{})
        : const <String, RegisterMeta>{};
    final types = _orgAnalyticFields(meta, frame.params, org);
    final fields = reportFormFields(
      meta.params,
      frame.params,
      ReportFormContext(
        accounts: dependent
            ? (ref.watch(accountsProvider).value ??
                  const <String, AccountMeta>{})
            : const {},
        kinds: dependent
            ? (ref.watch(subcontoKindsProvider).value ??
                  const <String, SubcontoKind>{})
            : const {},
        registers: registers,
        analyticTypes: {for (final t in types) t.type: t.label},
        analyticValues: {for (final t in types) t.type: t.values},
        typeNames: _analyticTypeNames(meta),
      ),
    );
    _ensureReprs(frame, fields);
    final techParams = _techParams(frame.code);
    final filters = [
      for (final f in hiddenFilters(meta.params, frame.params))
        if (!techParams.contains(f.name)) f,
    ];
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        DsPage.gutter,
        DsSpace.lg,
        DsPage.gutter,
        DsSpace.md,
      ),
      child: FocusTraversalGroup(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            FormBuilder(
              // A new frame or an applied variant rebuilds the form.
              key: ValueKey(
                'params:${frame.code}:${_stack.length}:$_paramsGeneration',
              ),
              fields: fields,
              values: frame.params,
              // «Початок — Кінець періоду» is a single «Період» field.
              periods: true,
              org: org,
              choice: (p) =>
                  reportChoiceRequest(frame.code, p.name, frame.params),
              onChanged: (name, v, {repr, required commit}) => _setParam(
                frame,
                meta,
                fields.firstWhere((f) => f.name == name),
                v,
                repr,
                commit: commit,
              ),
            ),
            if (filters.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: Wrap(
                  spacing: 8,
                  runSpacing: 4,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    const Text('Відбір:'),
                    // `status:report-filter-<param>`: a filter the report
                    // was opened with
                    for (final f in filters)
                      withSemanticsId(
                        'status:report-filter-${f.name}',
                        InputChip(
                          key: Key('report-filter-${f.name}'),
                          label: Text('${f.label}: ${f.value}'),
                          deleteButtonTooltipMessage: 'Зняти відбір',
                          onDeleted: () =>
                              setState(() => _clearParams(frame, [f.name])),
                        ),
                      ),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _resultView(BuildContext context, ReportFrame frame) {
    // The order follows the stored preference (also when the database
    // preferences arrive after the report was opened).
    ref.watch(layoutPrefsProvider.select((m) => m[_sortPref(frame.code)]));
    // The first run leaves the table's space empty, showing a spinner only past
    // the loading threshold; the table then appears immediately. A run over a
    // formed report keeps that report on screen.
    final result = frame.result;
    final (Object state, Widget child) = switch (frame) {
      ReportFrame(:final error?) => (
        'error',
        ErrorPanel(error: error, onRetry: _run),
      ),
      ReportFrame(result: null, loading: true) => (
        'loading',
        const LoadingIndicator(label: 'Формування звіту…'),
      ),
      ReportFrame(result: null) => (
        'empty',
        EmptyState(
          icon: DsIcons.report,
          message:
              'Задайте параметри і натисніть '
              '${AppCommands.withKey(context, '«Сформувати»', AppCommands.submit)}',
        ),
      ),
      _ => ('result', _resultTable(result!, frame)),
    };
    return DsDataSwitcher(state: state, child: child);
  }

  /// What the table needs under the parameters of the report.
  static double _leastResult(BuildContext context) =>
      DsGridSize.of(context).heightFor(1, footer: true) +
      _tablePadding.vertical;

  /// The padding around a report table.
  static const _tablePadding = EdgeInsets.fromLTRB(
    DsPage.gutter,
    DsSpace.xs,
    DsPage.gutter,
    DsPage.gutter,
  );

  Widget _resultTable(ReportResult result, ReportFrame frame) {
    return Padding(
      padding: _tablePadding,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (result.notices.isNotEmpty) ...[
            ServerNotices(
              key: const Key('report-notices'),
              result.notices,
              dense: true,
            ),
            const SizedBox(height: DsSpace.xs),
          ],
          Expanded(
            child: DsCard(
              clipBehavior: Clip.antiAlias,
              child: ReportTable(
                key: ValueKey('report-table-${_stack.length}'),
                result: result,
                collapsed: frame.collapsed,
                onToggle: _toggle,
                onDrill: _drill,
                onCellMenu: (c) => unawaited(_cellMenu(c)),
                focusNode: _tableFocus,
                sortable: _meta(frame.code)?.sortable ?? true,
                sort: _sortOf(frame.code),
                onSortChanged: (s) => _setSort(frame.code, s),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
