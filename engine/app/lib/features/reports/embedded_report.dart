import '../../core/ui/ds/ds.dart';

import 'dart:async';

import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/file_format.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/ui/error_view/error_view.dart';
import '../../core/ui/file_saver.dart';
import '../../shell/routes.dart';
import 'report_logic.dart';
import 'report_table.dart';

/// A formed report shown inside a feature page: a hierarchical table with
/// expand/collapse, drill-down (into the generic report viewer, a document or a
/// catalog item) and CSV export.
///
/// With [header] `false` only the table is shown: the place that holds it says
/// what it is and offers the CSV itself ([exportCsv]). The «Проводки» panel of
/// a card on a phone does this, because there the title and the buttons would
/// take four lines above the table and leave no row of it in sight.
class EmbeddedReport extends StatefulWidget {
  const EmbeddedReport({
    super.key,
    required this.code,
    required this.params,
    required this.result,
    this.autofocus = false,
    this.header = true,
  });

  /// Report code; used for drill-down parameters and the CSV file name.
  final String code;

  /// Parameters the report was formed with (inherited by drill-downs).
  final JsonMap params;
  final ReportResult result;
  final bool autofocus;

  /// The title of the report and its buttons (expand, collapse, CSV) over
  /// the table.
  final bool header;

  /// Saves [result] of report [code], formed with [params], as a CSV file in
  /// on-screen order and shows the outcome in a snack bar. It serves the «CSV»
  /// button and a menu entry in places without that button.
  static Future<void> exportCsv(
    BuildContext context, {
    required String code,
    required JsonMap params,
    required ReportResult result,
  }) async {
    try {
      final message = await saveTextFile(
        csvFileName(code, params),
        reportToCsv(result),
        mimeType: FileFormat.csv.mimeType,
      );
      if (context.mounted) showInfoSnack(context, message);
    } on Object catch (e) {
      if (context.mounted) showErrorSnack(context, e);
    }
  }

  @override
  State<EmbeddedReport> createState() => _EmbeddedReportState();
}

class _EmbeddedReportState extends State<EmbeddedReport> {
  Set<String> _collapsed = {};

  @override
  void didUpdateWidget(EmbeddedReport old) {
    super.didUpdateWidget(old);
    if (!identical(old.result, widget.result)) _collapsed = {};
  }

  void _toggle(String path) => setState(() {
    if (!_collapsed.remove(path)) _collapsed.add(path);
  });

  void _drill(DrillTarget target) {
    switch (target) {
      case ReportDrill(:final code):
        unawaited(
          context.push(
            AppRoutes.report(
              code,
              params: drillParams(widget.params, target),
              run: true,
            ),
          ),
        );
      case DocumentDrill(:final id):
        unawaited(context.push(AppRoutes.document(id)));
      case CatalogDrill(:final type, :final id):
        unawaited(context.push(AppRoutes.catalogItem(type, id)));
      // A report row drops it (`ReportRow.fromJson`): a diagnostic link.
      case PolicyDrill(:final option):
        unawaited(context.push(AppRoutes.accountingPolicyOption(option)));
    }
  }

  Future<void> _exportCsv() => EmbeddedReport.exportCsv(
    context,
    code: widget.code,
    params: widget.params,
    result: widget.result,
  );

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final r = widget.result;
    final title = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (r.title.isNotEmpty) Text(r.title, style: DsText.title(context)),
        if (r.subtitle.isNotEmpty)
          Text(r.subtitle, style: theme.textTheme.bodySmall),
      ],
    );
    final buttons = [
      // Only for a hierarchy: a flat result has nothing to collapse.
      if (hasExpandableRows(r.rows)) ...[
        ToolbarIconButton(
          key: Key('${widget.code}-expand-all'),
          tooltip: 'Розгорнути все',
          icon: DsIcons.expandAll,
          onPressed: () => setState(() => _collapsed = {}),
        ),
        ToolbarIconButton(
          key: Key('${widget.code}-collapse-all'),
          tooltip: 'Згорнути все',
          icon: DsIcons.collapseAll,
          onPressed: () => setState(() => _collapsed = expandablePaths(r.rows)),
        ),
      ],
      OutlinedButton.icon(
        key: Key('${widget.code}-csv'),
        onPressed: () => unawaited(_exportCsv()),
        icon: const Icon(DsIcons.download),
        label: Text(FileFormat.csv.label),
      ),
    ];
    // In a phone window the title goes above the buttons at full width, because
    // beside them it would be squeezed into four lines; wider windows put them
    // on one line.
    final phone = DsBreakpoint.isPhone(MediaQuery.sizeOf(context).width);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (widget.header) ...[
          if (phone) ...[
            title,
            Row(mainAxisAlignment: MainAxisAlignment.end, children: buttons),
          ] else
            Row(
              children: [
                Expanded(child: title),
                ...buttons,
              ],
            ),
          const SizedBox(height: DsSpace.md),
        ],
        // The notices of the server over the table (a payslip that needs a
        // recalculation, rows cut off).
        if (r.notices.isNotEmpty) ...[
          ServerNotices(
            key: Key('${widget.code}-notices'),
            r.notices,
            dense: true,
          ),
          const SizedBox(height: DsSpace.xs),
        ],
        Expanded(
          child: DsCard(
            clipBehavior: Clip.antiAlias,
            child: ReportTable(
              result: r,
              collapsed: _collapsed,
              onToggle: _toggle,
              onDrill: _drill,
              autofocus: widget.autofocus,
            ),
          ),
        ),
      ],
    );
  }
}
