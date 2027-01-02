import 'dart:async';

import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/period.dart';
import '../../core/models/models.dart';
import '../../core/ui/ds/ds.dart';
import '../../shell/routes.dart';

/// Report parameters keys that define the reporting interval.
const _intervalKeys = {'from', 'to', 'date', 'period', 'year'};

/// Location a diagnostic (or any) link leads to. Report links without their
/// own interval get the interval of [period] (the closed month), so that the
/// report shows the data the diagnostic is about rather than the session's
/// working period.
String linkLocation(DrillTarget link, {Period? period}) => switch (link) {
  DocumentDrill(:final id) => AppRoutes.document(id),
  CatalogDrill(:final type, :final id) => AppRoutes.catalogItem(type, id),
  PolicyDrill(:final option) => AppRoutes.accountingPolicyOption(option),
  ReportDrill(:final code, :final params) => AppRoutes.report(
    code,
    params: {
      if (period != null && !params.keys.any(_intervalKeys.contains)) ...{
        'from': period.fromIso,
        'to': period.toIso,
      },
      ...params,
    },
    run: true,
  ),
};

String linkLabel(DrillTarget link) => switch (link) {
  DocumentDrill() => 'Відкрити документ',
  ReportDrill() => 'Відкрити звіт',
  CatalogDrill() => 'Відкрити елемент довідника',
  PolicyDrill() => 'Відкрити облікову політику',
};

IconData linkIcon(DrillTarget link) => switch (link) {
  DocumentDrill() => DsIcons.doc,
  ReportDrill() => DsIcons.report,
  CatalogDrill() => DsIcons.book,
  PolicyDrill() => DsIcons.scales,
};

/// Opens [link] on top of the current page (Esc / back returns here).
/// [beforeNavigate] runs first (e.g. closes the dialog hosting the link);
/// the router is resolved before it, so [context] may be disposed by it.
void openLink(
  BuildContext context,
  DrillTarget link, {
  Period? period,
  VoidCallback? beforeNavigate,
}) {
  final router = GoRouter.of(context);
  beforeNavigate?.call();
  unawaited(router.push(linkLocation(link, period: period)));
}

/// The name of a table of a diagnostic in the semantics tree: its code with
/// everything but Latin letters, digits and `_` dropped
/// (`grid:explanation.<name>`).
String diagnosticTableId(String code) {
  final name = code.replaceAll(RegExp(r'[^A-Za-z0-9_]'), '_');
  return name.isEmpty ? 'table' : name;
}

IconData severityIcon(DiagnosticSeverity s) => switch (s) {
  DiagnosticSeverity.error => DsIcons.error,
  DiagnosticSeverity.warning => DsIcons.warning,
  DiagnosticSeverity.info => DsIcons.info,
};

StatusTone severityTone(DiagnosticSeverity s) => switch (s) {
  DiagnosticSeverity.error => StatusTone.error,
  DiagnosticSeverity.warning => StatusTone.warning,
  DiagnosticSeverity.info => StatusTone.info,
};

/// One explained problem: severity, message, cause, fix and a link to the
/// document or report that needs attention.
class DiagnosticTile extends StatelessWidget {
  const DiagnosticTile({
    super.key,
    required this.diagnostic,
    this.period,
    this.onNavigate,
    this.linkKey,
  });

  /// The key of the link («Відкрити документ»): with a text key the link
  /// is `action:<key>` in the semantics tree.
  final Key? linkKey;

  final Diagnostic diagnostic;

  /// Closed month the diagnostic belongs to (interval for report links).
  final Period? period;

  /// Called before navigating (e.g. to close a dialog).
  final VoidCallback? onNavigate;

  /// A narrower tile has its link under the text, so the text keeps the width.
  static const double _wide = 420;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) => _tile(context, narrow: box.maxWidth < _wide),
  );

  Widget _tile(BuildContext context, {required bool narrow}) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final d = diagnostic;
    final color = scheme.toneColor(severityTone(d.severity));
    final link = d.link;
    final secondary = TextStyle(color: scheme.onSurfaceVariant);
    final head = IntrinsicHeight(
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Container(width: 3, color: color),
          Expanded(
            child: _body(context, d, color, secondary, link, narrow: narrow),
          ),
        ],
      ),
    );
    final table = d.table;
    return Container(
      margin: const EdgeInsets.only(bottom: 6),
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        color: scheme.surface,
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
        border: Border.all(color: scheme.outlineVariant),
      ),
      child: table == null
          ? head
          : Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                head,
                // The breakdown of the diagnostic's number (a row per employee
                // in the vacation reserve inventory) uses the same table as a
                // calculation explanation. It takes focus and scrolls with the
                // arrows when it does not fit. A table cannot sit inside the
                // head's intrinsic height, because it measures its own width.
                DecoratedBox(
                  decoration: BoxDecoration(
                    border: Border(left: BorderSide(color: color, width: 3)),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.fromLTRB(8, 0, 10, 8),
                    child: DsTraceTable(
                      key: Key('diagnostic-table-${table.code}'),
                      table: table,
                      gridId:
                          'grid:explanation.${diagnosticTableId(table.code)}',
                    ),
                  ),
                ),
              ],
            ),
    );
  }

  Widget _body(
    BuildContext context,
    Diagnostic d,
    Color color,
    TextStyle secondary,
    DrillTarget? link, {
    required bool narrow,
  }) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final under = link != null && narrow;
    final button = link == null
        ? null
        : keyedAction(
            TextButton.icon(
              key: linkKey,
              onPressed: () => openLink(
                context,
                link,
                period: period,
                beforeNavigate: onNavigate,
              ),
              icon: Icon(linkIcon(link)),
              label: Text(linkLabel(link)),
            ),
          );
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 8, 10, 8),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Tooltip(
            message: d.severity.label,
            child: Icon(severityIcon(d.severity), color: color, size: 18),
          ),
          const SizedBox(width: 8),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  d.message,
                  style: const TextStyle(fontWeight: DsFontWeight.strong),
                ),
                if (d.cause case final cause? when cause.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.only(top: 4),
                    child: Text.rich(
                      TextSpan(
                        children: [
                          const TextSpan(
                            text: 'Причина: ',
                            style: TextStyle(fontWeight: DsFontWeight.strong),
                          ),
                          TextSpan(text: cause),
                        ],
                      ),
                      style: secondary,
                    ),
                  ),
                if (d.fix case final fix? when fix.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.only(top: 2),
                    child: Text.rich(
                      TextSpan(
                        children: [
                          const TextSpan(
                            text: 'Як виправити: ',
                            style: TextStyle(fontWeight: DsFontWeight.strong),
                          ),
                          TextSpan(text: fix),
                        ],
                      ),
                      style: secondary,
                    ),
                  ),
                // A diagnostic's code (`vacation_reserve_accrued`) is an
                // internal program identifier, not text for the accountant, so
                // only the severity is shown.
                if (d.code.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.only(top: 2),
                    child: Text(
                      d.severity.label,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: scheme.outline,
                      ),
                    ),
                  ),
                if (under) button!,
              ],
            ),
          ),
          if (button != null && !under) ...[const SizedBox(width: 8), button],
        ],
      ),
    );
  }
}

/// Vertical list of diagnostics with an empty state.
class DiagnosticList extends StatelessWidget {
  const DiagnosticList({
    super.key,
    required this.diagnostics,
    this.period,
    this.emptyText = 'Зауважень немає',
    this.checked = true,
    this.emptyIcon = DsIcons.clock,
    this.onNavigate,
    this.shrinkWrap = false,
    this.semanticsId,
  });

  /// The list's name in the semantics tree: the list is `grid:<semanticsId>`,
  /// the diagnostic at position `p` (errors first) is `grid:<semanticsId>/<p>`,
  /// and its link is `action:<semanticsId>-open-<p>`. An empty list shows its
  /// empty text. `null` means no identifiers.
  final String? semanticsId;

  final List<Diagnostic> diagnostics;
  final Period? period;
  final String emptyText;

  /// Whether there was a check at all: only then an empty list has the green
  /// tick; otherwise it has [emptyIcon].
  final bool checked;

  /// The icon of an empty list that was not [checked]: a step to be done has the
  /// clock, a step that had no data has the dash.
  final IconData emptyIcon;
  final VoidCallback? onNavigate;
  final bool shrinkWrap;

  /// A severity's rank in [sorted], set by its meaning, not by the order of
  /// values in the server's enum.
  static int _rank(DiagnosticSeverity s) => switch (s) {
    DiagnosticSeverity.error => 0,
    DiagnosticSeverity.warning => 1,
    DiagnosticSeverity.info => 2,
  };

  /// Errors first, then warnings, then information; stable within a group.
  static List<Diagnostic> sorted(List<Diagnostic> list) {
    final indexed = list.indexed.toList()
      ..sort((a, b) {
        final s = _rank(a.$2.severity).compareTo(_rank(b.$2.severity));
        return s != 0 ? s : a.$1.compareTo(b.$1);
      });
    return [for (final e in indexed) e.$2];
  }

  @override
  Widget build(BuildContext context) {
    final id = semanticsId;
    return withSemanticsId(id == null ? null : 'grid:$id', _list(context));
  }

  Widget _list(BuildContext context) {
    final id = semanticsId;
    if (diagnostics.isEmpty) {
      final scheme = Theme.of(context).colorScheme;
      return Padding(
        padding: const EdgeInsets.all(12),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (checked)
              const CheckMark(size: 18)
            else
              Icon(emptyIcon, color: scheme.onSurfaceVariant, size: 18),
            const SizedBox(width: 8),
            Flexible(
              child: Text(
                emptyText,
                style: TextStyle(color: scheme.onSurfaceVariant),
              ),
            ),
          ],
        ),
      );
    }
    final items = sorted(diagnostics);
    final tiles = [
      for (final (p, d) in items.indexed)
        withSemanticsId(
          id == null ? null : 'grid:$id/$p',
          DiagnosticTile(
            diagnostic: d,
            period: period,
            onNavigate: onNavigate,
            linkKey: id == null ? null : Key('$id-open-$p'),
          ),
        ),
    ];
    if (shrinkWrap) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: tiles,
      );
    }
    return ListView(padding: const EdgeInsets.all(8), children: tiles);
  }
}
