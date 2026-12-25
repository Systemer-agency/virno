import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/models/models.dart';
import '../../core/models/report_variant.dart';
import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';
import '../../core/ui/actions/app_action.dart';
import '../../core/ui/ds/ds.dart';
import '../../shell/routes.dart';
import 'report_table.dart' show ReportCellRef;

// The reports (the «Звіти» list, the report viewer and the addresses under
// `/reports`) take whatever only a module knows from the slot [reportViewer].
// The host, not the module, decides where each part goes:
//
// | Part            | Where                                                       |
// |-----------------|-------------------------------------------------------------|
// | `pages`         | under `/reports`, before `/reports/:code`                   |
// | `redirect`      | `/reports/<code>` redirects elsewhere (keyed by the report) |
// | `variantForms`  | `/reports/<code>?variant=<id>` takes the variant's form     |
// | `list.actions`  | first in the «Звіти» bar; their keys work there             |
// | `list.leading`  | rows after the favourites, before the ready reports         |
// | `list.trailing` | rows after the ready reports                                |
// | `buttons`       | the viewer's bar, before «CSV» / «XLSX»                     |
// | `cellOptions`   | the cell menu, after «Розшифрувати»                         |
// | `hiddenParams`  | hidden parameters never shown as filter chips               |

/// What the report viewer passes to an extension.
final class ReportViewContext {
  const ReportViewContext({
    required this.context,
    required this.ref,
    required this.report,
    required this.variant,
    required this.atRoot,
  });

  final BuildContext context;
  final WidgetRef ref;

  /// The code of the shown frame's report (a drill-down changes it).
  final String report;

  /// The saved variant the first frame shows (`?variant=<id>` of a report
  /// with `variantForms`); `null` for a report opened by its code.
  final VariantInfo? variant;

  /// The first frame is shown: no drill-down is open.
  final bool atRoot;
}

/// A button a module adds to the bar of the viewer.
final class ReportViewerButton {
  const ReportViewerButton({
    required this.id,
    required this.tooltip,
    required this.icon,
    required this.run,
    this.shortcut,
    this.shown = true,
  });

  /// The key of the button is `report-<id>`.
  final String id;
  final String tooltip;
  final IconData icon;

  /// Works while the viewer is open, whether the button is [shown] or not.
  final SingleActivator? shortcut;

  /// Whether the button is shown in the bar.
  final bool shown;
  final VoidCallback run;
}

/// What a cell's menu (right button, Shift+F10) passes to an extension.
final class ReportCellContext {
  const ReportCellContext({
    required this.context,
    required this.ref,
    required this.cell,
  });

  final BuildContext context;
  final WidgetRef ref;
  final ReportCellRef cell;
}

/// An entry a module adds to the menu of a cell: it opens a new frame of
/// the viewer.
final class ReportCellOption {
  const ReportCellOption({
    required this.id,
    required this.label,
    required this.icon,
    required this.open,
  });

  /// The key of the entry is `cell-menu-<id>`.
  final String id;
  final String label;
  final IconData icon;

  /// The drill-down that the entry opens; `null` opens nothing (the user
  /// cancelled).
  final Future<ReportDrill?> Function() open;
}

/// What the report list passes to an extension.
final class ReportListContext {
  const ReportListContext({
    required this.context,
    required this.ref,
    required this.search,
  });

  final BuildContext context;
  final WidgetRef ref;

  /// The text of «Пошук звіту», folded (`searchFold`); empty means no search.
  final String search;
}

/// A row of the report list: a ready report or something a module adds (a saved
/// variant, a template).
class ReportEntry {
  const ReportEntry({
    required this.label,
    required this.group,
    required this.code,
    required this.location,
    required this.icon,
    this.report,
    this.hint,
    this.editLocation,
    this.markDeleted,
  });

  factory ReportEntry.report(ReportMeta r, {required String group}) =>
      ReportEntry(
        label: r.label,
        group: group,
        code: r.code,
        location: AppRoutes.report(r.code),
        icon: DsIcons.report,
        report: r,
      );

  final String label;

  /// The column «Розділ».
  final String group;

  /// The column «Код» (the developer view).
  final String code;

  /// Where Enter or a double click goes.
  final String location;

  /// The icon of a row that is not a ready report (a ready report has its
  /// star).
  final IconData icon;

  /// The ready report of the row; `null` for a row of a module.
  final ReportMeta? report;
  final String? hint;

  /// Where Ctrl+Shift+E goes («налаштувати»); with `null` the key does nothing.
  final String? editLocation;

  /// Del («Позначити на вилучення»): asks and reports by itself; `null` if the
  /// row cannot be marked.
  final Future<void> Function(BuildContext context, WidgetRef ref)? markDeleted;
}

/// What a module adds to the list of reports.
final class ReportListPart {
  const ReportListPart({this.actions, this.leading, this.trailing});

  /// Buttons in the «Звіти» bar, before the filter chips.
  final List<AppAction> Function(ReportListContext ctx)? actions;

  /// Rows after the favourites, before the ready reports.
  final List<ReportEntry> Function(ReportListContext ctx)? leading;

  /// Rows after the ready reports.
  final List<ReportEntry> Function(ReportListContext ctx)? trailing;
}

/// What a module adds to reports. `reportViewer.add(…)` applies to every
/// report, `reportViewer.on(code, …)` to report `code` ([redirect] and
/// [variantForms] are read for the report in the address).
final class ReportExtension {
  const ReportExtension({
    this.pages = const [],
    this.redirect,
    this.variantForms = false,
    this.list,
    this.buttons,
    this.cellOptions,
    this.hiddenParams = const {},
  });

  /// Pages under `/reports` (paths relative to it), matched before
  /// `/reports/:code`.
  final List<RouteBase> pages;

  /// Where `/reports/<code>` redirects to, depending on its query; `null` means
  /// no redirect.
  final String? Function(Map<String, String> query)? redirect;

  /// Whether a saved variant of the report brings its own parameter form
  /// (`report.variant.get` → `params`); `/reports/<code>?variant=<id>` shows it
  /// under the variant's name.
  final bool variantForms;

  final ReportListPart? list;
  final List<ReportViewerButton> Function(ReportViewContext ctx)? buttons;
  final List<ReportCellOption> Function(ReportCellContext ctx)? cellOptions;

  /// Hidden parameters of a report that are not filters (a spec, the key
  /// of a cell): never shown as filter chips or in a crumb.
  final Set<String> hiddenParams;
}

/// Module extensions of the reports.
const reportViewer = Slot<ReportExtension>('reports.viewer');

/// The extensions for every report and, if [report] is given, for that report.
ReportExtensions reportExtensionsOf(ActiveModules modules, [String? report]) =>
    ReportExtensions.merge([
      ...modules.of(reportViewer),
      if (report != null) ...modules.of(reportViewer, report),
    ]);

/// The merged report extensions, all in module order (`lib/modules.dart`), with
/// the additions for every report first.
final class ReportExtensions {
  ReportExtensions.merge(Iterable<ReportExtension> all)
    : _all = List.unmodifiable(all);

  final List<ReportExtension> _all;

  List<RouteBase> get pages => [for (final e in _all) ...e.pages];

  /// The first redirect that names a location.
  String? redirect(Map<String, String> query) {
    for (final e in _all) {
      if (e.redirect?.call(query) case final to?) return to;
    }
    return null;
  }

  bool get variantForms => _all.any((e) => e.variantForms);

  Set<String> get hiddenParams => {for (final e in _all) ...e.hiddenParams};

  List<AppAction> listActions(ReportListContext ctx) => [
    for (final e in _all) ...?e.list?.actions?.call(ctx),
  ];

  List<ReportEntry> listLeading(ReportListContext ctx) => [
    for (final e in _all) ...?e.list?.leading?.call(ctx),
  ];

  List<ReportEntry> listTrailing(ReportListContext ctx) => [
    for (final e in _all) ...?e.list?.trailing?.call(ctx),
  ];

  List<ReportViewerButton> buttons(ReportViewContext ctx) => [
    for (final e in _all) ...?e.buttons?.call(ctx),
  ];

  List<ReportCellOption> cellOptions(ReportCellContext ctx) => [
    for (final e in _all) ...?e.cellOptions?.call(ctx),
  ];
}
