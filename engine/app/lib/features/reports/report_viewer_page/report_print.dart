import 'dart:async';

import 'package:flutter/services.dart';
import 'package:intl/intl.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/data_display.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/file_saver.dart';
import '../../../core/ui/grid_sort.dart';
import '../print_service.dart';
import '../report_logic.dart';
import '../report_params.dart';

/// Everything a printed report shows besides the table.
class PrintDocument {
  const PrintDocument({
    required this.result,
    required this.title,
    required this.generatedAt,
    this.orgName,
    this.params = const [],
    this.landscape = false,
    this.collapsed = const {},
    this.sort,
  });

  final ReportResult result;
  final String title;
  final String? orgName;

  /// Parameter labels and display values (`Рахунок: 36`).
  final List<(String, String)> params;
  final DateTime generatedAt;
  final bool landscape;

  /// Collapsed row paths: the printout shows what the screen shows.
  final Set<String> collapsed;

  /// Row order on screen (`null` keeps the order as formed).
  final GridSort? sort;

  List<VisibleRow> get rows =>
      visibleRows(result.rows, collapsed, sort: sort, columns: result.columns);

  PrintDocument copyWith({bool? landscape}) => PrintDocument(
    result: result,
    title: title,
    generatedAt: generatedAt,
    orgName: orgName,
    params: params,
    landscape: landscape ?? this.landscape,
    collapsed: collapsed,
    sort: sort,
  );
}

/// Reports with many columns do not fit a portrait page.
bool prefersLandscape(ReportResult r) => r.columns.length > 6;

/// A report's parameters as listed for the printed header. The organization is
/// printed separately, and the interval is in the subtitle.
List<(String, String)> printableParams(ReportMeta? meta, JsonMap params) {
  if (meta == null) return const [];
  const skip = {'org', 'from', 'to', 'date', 'period', 'year'};
  return [
    for (final p in meta.params)
      if (!p.hidden && !skip.contains(p.name) && params[p.name] != null)
        if (displayFieldValue(p, params) case final v when v.isNotEmpty)
          (p.label, v),
    for (final f in hiddenFilters(meta.params, params)) (f.label, f.value),
  ];
}

String _esc(String s) => s
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');

String _cellText(ReportColumn c, Object? v) =>
    v == null ? '' : Fmt.byKind(c.type, v);

final _stamp = DateFormat('dd.MM.yyyy HH:mm');

/// Self-contained print-ready HTML (repeated table header, no page
/// breaks inside rows). Collapsed groups are printed collapsed.
String reportToHtml(PrintDocument doc) {
  final r = doc.result;
  final cols = r.columns;
  final b = StringBuffer()
    ..write('<!DOCTYPE html>\n<html lang="uk">\n<head>\n')
    ..write('<meta charset="utf-8">\n')
    ..write('<title>${_esc(doc.title)}</title>\n')
    ..write('<style>\n')
    ..write('@page { size: A4 ${doc.landscape ? 'landscape' : 'portrait'}; ')
    ..write('margin: 12mm 10mm; }\n')
    ..write(
      'body { font-family: "Segoe UI", Roboto, Arial, sans-serif; '
      'font-size: 9pt; color: #000; margin: 0; }\n',
    )
    ..write('.org { font-size: 9pt; margin-bottom: 2mm; }\n')
    ..write('h1 { font-size: 13pt; margin: 0 0 1mm; }\n')
    ..write('.subtitle { margin-bottom: 2mm; }\n')
    ..write('.params { margin-bottom: 3mm; color: #333; }\n')
    ..write('table { border-collapse: collapse; width: 100%; }\n')
    ..write('thead { display: table-header-group; }\n')
    ..write('tfoot { display: table-row-group; }\n')
    ..write('tr { page-break-inside: avoid; }\n')
    ..write(
      'th, td { border: 0.5pt solid #555; padding: 1mm 1.5mm; '
      'vertical-align: top; }\n',
    )
    ..write('th { background: #e8e8e8; font-weight: 600; text-align: left; }\n')
    ..write('th.group { text-align: center; }\n')
    ..write('.num { text-align: right; white-space: nowrap; ')
    ..write('font-variant-numeric: tabular-nums; }\n')
    ..write('tr.group td { font-weight: 600; background: #f3f3f3; }\n')
    ..write(
      'tr.total td, tfoot td { font-weight: 700; background: #e8e8e8; }\n',
    )
    ..write('.footer { margin-top: 8mm; display: flex; ')
    ..write('justify-content: space-between; }\n')
    ..write('.sign { margin-top: 6mm; }\n')
    ..write('</style>\n</head>\n<body>\n');
  final org = doc.orgName;
  if (org != null && org.isNotEmpty) {
    b.write('<div class="org">${_esc(org)}</div>\n');
  }
  b.write('<h1>${_esc(doc.title)}</h1>\n');
  if (r.subtitle.isNotEmpty) {
    b.write('<div class="subtitle">${_esc(r.subtitle)}</div>\n');
  }
  if (doc.params.isNotEmpty) {
    final text = doc.params.map((p) => '${p.$1}: ${p.$2}').join('; ');
    b.write('<div class="params">${_esc(text)}</div>\n');
  }
  b.write('<table>\n<thead>');
  String th(ReportColumn c, [String extra = '']) {
    final attrs = [
      if (c.type.isNumeric) 'class="num"',
      if (c.hint != null) 'title="${_esc(c.hint!)}"',
      if (extra.isNotEmpty) extra,
    ];
    return '<th${attrs.isEmpty ? '' : ' ${attrs.join(' ')}'}>'
        '${_esc(c.label)}</th>';
  }

  final spans = columnSpans(cols);
  if (spans.isEmpty) {
    b.write('<tr>');
    for (final c in cols) {
      b.write(th(c));
    }
    b.write('</tr>');
  } else {
    // Two-tier header: a group spans its columns, a column
    // without a group spans both rows.
    b.write('<tr>');
    for (final span in spans) {
      if (span.group == null) {
        b.write(th(cols[span.start], 'rowspan="2"'));
      } else {
        b.write(
          '<th colspan="${span.count}" class="group">'
          '${_esc(span.group!)}</th>',
        );
      }
    }
    b.write('</tr>\n<tr>');
    for (final span in spans) {
      if (span.group == null) continue;
      for (var i = span.start; i < span.start + span.count; i++) {
        b.write(th(cols[i]));
      }
    }
    b.write('</tr>');
  }
  b.write('</thead>\n<tbody>\n');
  for (final v in doc.rows) {
    final style = switch (v.row.style) {
      ReportRowStyle.group => ' class="group"',
      ReportRowStyle.total => ' class="total"',
      ReportRowStyle.normal => '',
    };
    b.write('<tr$style>');
    for (var i = 0; i < cols.length; i++) {
      final c = cols[i];
      final text = _esc(_cellText(c, v.row.cells[c.key]));
      final level = rowLevel(v);
      final attrs = [
        if (c.type.isNumeric) 'class="num"',
        if (i == 0 && level > 0) 'style="padding-left: ${1.5 + level * 4}mm"',
      ];
      b.write('<td${attrs.isEmpty ? '' : ' ${attrs.join(' ')}'}>$text</td>');
    }
    b.write('</tr>\n');
  }
  b.write('</tbody>\n');
  if (r.hasColumnTotals) {
    b.write('<tfoot><tr>');
    for (var i = 0; i < cols.length; i++) {
      final c = cols[i];
      final v = r.totals[c.key];
      final text = v == null && i == 0 ? 'Разом' : _cellText(c, v);
      b.write(
        '<td${c.type.isNumeric ? ' class="num"' : ''}>${_esc(text)}</td>',
      );
    }
    b.write('</tr></tfoot>\n');
  }
  b
    ..write('</table>\n')
    ..write('<div class="footer"><div class="sign">')
    ..write('Головний бухгалтер ____________________</div>')
    ..write(
      '<div class="sign">Сформовано: '
      '${_esc(_stamp.format(doc.generatedAt))}</div></div>\n',
    )
    ..write('</body>\n</html>\n');
  return b.toString();
}

/// File name of a saved print version: `trial_balance_2026-03-31.html`.
String htmlFileName(String code, JsonMap params) =>
    csvFileName(code, params).replaceFirst(RegExp(r'\.csv$'), '.html');

/// Opens the full-screen print preview of [doc].
Future<void> showPrintPreview(
  BuildContext context, {
  required PrintDocument doc,
  required String fileName,
}) => showAppDialog<void>(
  context,
  builder: (context) => AppDialog.frame(
    key: const Key('print-preview-dialog'),
    size: DialogSize.full,
    child: ReportPrintPreview(doc: doc, fileName: fileName),
  ),
);

/// Paper-like preview: white page of A4 proportions, black-on-white table. «Друкувати» sends the HTML version to the printer.
class ReportPrintPreview extends StatefulWidget {
  const ReportPrintPreview({
    super.key,
    required this.doc,
    required this.fileName,
  });

  final PrintDocument doc;
  final String fileName;

  @override
  State<ReportPrintPreview> createState() => _ReportPrintPreviewState();
}

class _ReportPrintPreviewState extends State<ReportPrintPreview> {
  late PrintDocument _doc = widget.doc;

  /// Page width in logical pixels (A4 at 96 dpi).
  double get _pageWidth => _doc.landscape ? 1123 : 794;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    // On a phone the «Альбомна» switch and «Зберегти HTML» go into «⋮» and
    // «Друкувати» stays, so the title bar fits «Закрити», the title and the
    // main button into 390 points (otherwise they would overlap).
    final compact = DsBreakpoint.isCompactWindow(MediaQuery.sizeOf(context));
    final actions = [
      if (compact)
        AppAction(
          id: 'landscape',
          label: _doc.landscape ? 'Книжкова орієнтація' : 'Альбомна орієнтація',
          icon: _doc.landscape ? Icons.crop_portrait : Icons.crop_landscape,
          run: () async {
            setState(() => _doc = _doc.copyWith(landscape: !_doc.landscape));
            return null;
          },
        ),
      AppAction(
        id: 'saveHtml',
        label: 'Зберегти HTML',
        icon: Icons.download,
        run: () => saveTextFile(
          widget.fileName,
          reportToHtml(_doc),
          mimeType: 'text/html',
        ),
      ),
      AppAction(
        id: 'print',
        label: 'Друкувати',
        icon: Icons.print,
        shortcut: AppCommands.print,
        primary: true,
        run: () => printHtml(reportToHtml(_doc)),
      ),
    ];
    return ActionHost(
      actions: actions,
      child: Focus(
        autofocus: true,
        child: Scaffold(
          backgroundColor: scheme.surfaceContainerHighest,
          appBar: AppBar(
            leading: ToolbarIconButton(
              tooltip: AppCommands.withKey(
                context,
                'Закрити',
                const SingleActivator(LogicalKeyboardKey.escape),
              ),
              icon: Icons.close,
              onPressed: () => Navigator.of(context).pop(),
            ),
            title: Text(
              'Друк: ${_doc.title}',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            actions: [
              if (!compact) ...[
                Row(
                  children: [
                    const Text('Альбомна'),
                    Switch(
                      key: const Key('print-landscape'),
                      value: _doc.landscape,
                      onChanged: (v) =>
                          setState(() => _doc = _doc.copyWith(landscape: v)),
                    ),
                  ],
                ),
                const SizedBox(width: 8),
              ],
              const ActionFold(child: ActionButtons()),
              const SizedBox(width: 12),
            ],
          ),
          body: LayoutBuilder(
            builder: (context, constraints) {
              final width = constraints.maxWidth - 32 < _pageWidth
                  ? constraints.maxWidth - 32
                  : _pageWidth;
              return Center(
                child: Container(
                  key: const Key('print-page'),
                  width: width,
                  margin: const EdgeInsets.symmetric(vertical: 16),
                  decoration: const BoxDecoration(
                    color: DsPaper.sheet,
                    boxShadow: [
                      BoxShadow(blurRadius: 6, color: DsPaper.shadow),
                    ],
                  ),
                  child: _PaperContent(doc: _doc),
                ),
              );
            },
          ),
        ),
      ),
    );
  }
}

class _PaperContent extends StatelessWidget {
  const _PaperContent({required this.doc});

  final PrintDocument doc;

  // A sheet of paper: fixed ink on white, regardless of the theme (DsPaper).
  static const _ink = DsPaper.ink;
  static const _rule = DsPaper.rule;
  static const _headBg = DsPaper.headBackground;
  static const _groupBg = DsPaper.groupBackground;

  @override
  Widget build(BuildContext context) {
    final r = doc.result;
    final rows = doc.rows;
    const base = TextStyle(color: _ink, fontSize: DsPaper.fontSize);
    final header = <Widget>[
      if (doc.orgName case final org? when org.isNotEmpty)
        Text(org, style: base),
      const SizedBox(height: 6),
      Text(
        doc.title,
        style: base.copyWith(
          fontSize: DsPaper.titleFontSize,
          fontWeight: FontWeight.w700,
        ),
      ),
      if (r.subtitle.isNotEmpty) Text(r.subtitle, style: base),
      if (doc.params.isNotEmpty)
        Padding(
          padding: const EdgeInsets.only(top: 2),
          child: Text(
            doc.params.map((p) => '${p.$1}: ${p.$2}').join('; '),
            style: base.copyWith(color: DsPaper.inkMuted),
          ),
        ),
      const SizedBox(height: 10),
      _header(r.columns, base.copyWith(fontWeight: FontWeight.w600)),
    ];
    final footer = <Widget>[
      if (r.hasColumnTotals)
        _row(
          [
            for (var i = 0; i < r.columns.length; i++)
              r.totals[r.columns[i].key] == null && i == 0
                  ? 'Разом'
                  : _cellText(r.columns[i], r.totals[r.columns[i].key]),
          ],
          r.columns,
          base.copyWith(fontWeight: FontWeight.w700),
          _headBg,
          0,
        ),
      const SizedBox(height: 28),
      Wrap(
        alignment: WrapAlignment.spaceBetween,
        spacing: 24,
        runSpacing: 12,
        children: [
          Text('Головний бухгалтер ____________________', style: base),
          Text('Сформовано: ${_stamp.format(doc.generatedAt)}', style: base),
        ],
      ),
    ];
    return ListView.builder(
      padding: const EdgeInsets.all(36),
      itemCount: header.length + rows.length + footer.length,
      itemBuilder: (context, i) {
        if (i < header.length) return header[i];
        final j = i - header.length;
        if (j < rows.length) {
          final v = rows[j];
          final bold = v.row.style != ReportRowStyle.normal;
          return _row(
            [for (final c in r.columns) _cellText(c, v.row.cells[c.key])],
            r.columns,
            bold ? base.copyWith(fontWeight: FontWeight.w600) : base,
            switch (v.row.style) {
              ReportRowStyle.group => _groupBg,
              ReportRowStyle.total => _headBg,
              ReportRowStyle.normal => null,
            },
            rowLevel(v),
          );
        }
        return footer[j - rows.length];
      },
    );
  }

  static int _flex(ReportColumn c, int i) =>
      i == 0 ? 4 : (c.type.isNumeric ? 2 : 3);

  Widget _headCell(
    String text,
    TextStyle style, {
    bool center = false,
    bool numeric = false,
  }) => Container(
    padding: const EdgeInsets.fromLTRB(4, 2, 4, 2),
    alignment: center
        ? Alignment.center
        : (numeric ? Alignment.centerRight : Alignment.centerLeft),
    decoration: BoxDecoration(border: Border.all(color: _rule, width: 0.5)),
    child: Text(
      text,
      textAlign: center
          ? TextAlign.center
          : (numeric ? TextAlign.right : TextAlign.left),
      style: style,
    ),
  );

  /// Header of the paper table: one tier, or two if columns have groups (a
  /// group spans its columns, a column without a group spans both tiers).
  Widget _header(List<ReportColumn> cols, TextStyle style) {
    final spans = columnSpans(cols);
    if (spans.isEmpty) {
      return _row([for (final c in cols) c.label], cols, style, _headBg, 0);
    }
    return Container(
      key: const Key('print-two-tier-header'),
      color: _headBg,
      child: IntrinsicHeight(
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final span in spans)
              Expanded(
                flex: [
                  for (var i = span.start; i < span.start + span.count; i++)
                    _flex(cols[i], i),
                ].fold<int>(0, (a, b) => a + b),
                child: span.group == null
                    ? _headCell(
                        cols[span.start].label,
                        style,
                        numeric: cols[span.start].type.isNumeric,
                      )
                    : Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          _headCell(span.group!, style, center: true),
                          Expanded(
                            child: Row(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              children: [
                                for (
                                  var i = span.start;
                                  i < span.start + span.count;
                                  i++
                                )
                                  Expanded(
                                    flex: _flex(cols[i], i),
                                    child: _headCell(
                                      cols[i].label,
                                      style,
                                      numeric: cols[i].type.isNumeric,
                                    ),
                                  ),
                              ],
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

  Widget _row(
    List<String> texts,
    List<ReportColumn> cols,
    TextStyle style,
    Color? bg,
    int level,
  ) {
    return Container(
      color: bg,
      child: IntrinsicHeight(
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (var i = 0; i < cols.length; i++)
              Expanded(
                flex: _flex(cols[i], i),
                child: Container(
                  padding: EdgeInsets.fromLTRB(
                    4 + (i == 0 ? level * 12.0 : 0),
                    2,
                    4,
                    2,
                  ),
                  decoration: BoxDecoration(
                    border: Border.all(color: _rule, width: 0.5),
                  ),
                  child: Text(
                    texts[i],
                    textAlign: cols[i].type.isNumeric
                        ? TextAlign.right
                        : TextAlign.left,
                    style: cols[i].type.isNumeric
                        ? style.copyWith(fontFeatures: _tabular)
                        : style,
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }

  static const _tabular = [FontFeature.tabularFigures()];
}
