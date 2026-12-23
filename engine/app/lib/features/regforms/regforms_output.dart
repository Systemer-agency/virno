import 'dart:convert';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:intl/intl.dart';

import '../../core/format/formatters.dart';
import '../../core/ui/file_saver.dart';
import 'regforms_models.dart';
import 'regforms_print.dart';

/// A file picked by the user.
class PickedFile {
  const PickedFile(this.name, this.bytes);

  final String name;
  final Uint8List bytes;
}

/// Where the screen puts files and printouts. Tests override it.
class RegOutput {
  const RegOutput();

  /// Saves the bytes of an exported file as they are.
  Future<String> save(String fileName, List<int> bytes, String mimeType) =>
      saveBytesFile(fileName, bytes, mimeType: mimeType);

  /// Opens the print-ready HTML of a package where the accountant can print it
  /// ([openPrintout]): in a new browser tab rather than a print dialog that
  /// blocks the client.
  Future<String> print(String html) => openPrintout(html);

  /// Prompts for a DPS XML file (or a package ZIP).
  Future<PickedFile?> pick() async {
    final file = await openFile(
      acceptedTypeGroups: const [
        XTypeGroup(label: 'Файли звітності ДПС (*.xml)', extensions: ['xml']),
        XTypeGroup(label: 'Усі файли'),
      ],
    );
    if (file == null) return null;
    return PickedFile(file.name, await file.readAsBytes());
  }
}

final regOutputProvider = Provider<RegOutput>((ref) => const RegOutput());

/// Decodes the `base64` of an exported file.
Uint8List decodeDownload(RegDownload d) => base64Decode(d.base64);

final _number = RegExp(r'^-?\d+\.\d+$');
final _isoDate = RegExp(r'^\d{4}-\d{2}-\d{2}$');

/// A tag of a classifier code: `HKVED`, `HKOATUU`, `T1RXXXXG1S_KVED`.
final _classifierTag = RegExp('^HK|KVED');

/// Whether [tag] holds a code that only looks like a number: the КВЕД «62.01»
/// (`HKVED`) is not the sum 62,01, and neither are the КОПФГ, КАТОТТГ, or the
/// codes of the tax office and of the individual.
bool isRegCodeTag(String tag) =>
    _classifierTag.hasMatch(tag) ||
    const {
      'TIN',
      'HTIN',
      'HNPDV',
      'C_REG',
      'C_RAJ',
      'C_STI_ORIG',
      'HZIP',
    }.contains(tag);

/// Formats a field value as the printed form shows it: sums with a decimal
/// comma and spaces between thousands, dates as `ДД.ММ.РРРР`, a mark as «Х».
/// The field's XSD type ([type], `RegFile.fieldTypes`) decides: a text or an
/// integer is shown as is, whatever it looks like (the profession code «2132.2»
/// is not the sum 2 132,20). Without a type (an older server), whole numbers
/// stay as they are, since they may be codes (ІПН, КОАТУУ), and so does the
/// value of a code [tag] ([isRegCodeTag]).
String regValueText(Object? v, {String? tag, RegformFieldTypeKind? type}) {
  if (v == null) return '';
  if (v is bool) return v ? 'Х' : '';
  final s = '$v';
  switch (type) {
    // A text (the code of the classifier of professions «2132.2», the КВЕД
    // «62.01») and an integer (a code, a count) are shown as they are.
    case RegformFieldTypeKind.text || RegformFieldTypeKind.integer:
      return s;
    case RegformFieldTypeKind.date:
      return Fmt.date(s);
    case null ||
        RegformFieldTypeKind.intUah ||
        RegformFieldTypeKind.kop ||
        RegformFieldTypeKind.thousand1 ||
        RegformFieldTypeKind.thousand0 ||
        RegformFieldTypeKind.decimal ||
        RegformFieldTypeKind.chk:
      break;
  }
  if (tag != null && isRegCodeTag(tag)) return s;
  if (_number.hasMatch(s)) return Fmt.amount(s);
  if (_isoDate.hasMatch(s)) return Fmt.date(s);
  return s;
}

/// The heading of table column [tag] in a file of form [code]: the graph on the
/// official form and its name if the module describes them («гр. 14 Код
/// класифікатора професій»), otherwise just the tag.
String regColumnTitle(List<RegForm> forms, String code, String tag) {
  final info = regFieldOf(forms, code, tag);
  final title = [?info?.place, ?info?.label].join(' ');
  return title.isEmpty ? tag : title;
}

String _esc(String s) => s
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');

/// Sorts [tags] of the file of form [code] in the order the module describes
/// its fields (the graphs of a table: гр. 2, 3а, 3, 4а…), then by tag.
List<String> regOrdered(
  List<RegForm> forms,
  String code,
  Iterable<String> tags,
) {
  final described = regFieldsOf(forms, code);
  final order = <String, int>{
    for (var i = 0; i < described.length; i++) described[i].tag: i,
  };
  return tags.toList()..sort((a, b) {
    final ia = order[a];
    final ib = order[b];
    if (ia != null && ib != null) return ia.compareTo(ib);
    if (ia != null) return -1;
    if (ib != null) return 1;
    return a.compareTo(b);
  });
}

final _stamp = DateFormat('dd.MM.yyyy HH:mm');

/// Print-ready HTML of a built package's values: a printout for reconciliation,
/// not the official form. The DPS receives the XML file (ст. 49.4 ПКУ; format:
/// наказ Міндоходів від 29.11.2013 № 729); this sheet lets the accountant check
/// the figures and keep them with the file.
String regPackageHtml({
  required RegBuild build,
  required List<RegForm> forms,
  required DateTime generatedAt,
  String? orgName,
  String? orgCode,
}) {
  final main = forms.where((f) => f.code == build.form).firstOrNull;
  final out = StringBuffer()
    ..write('<!DOCTYPE html><html lang="uk"><head><meta charset="utf-8">')
    ..write('<title>${_esc('${build.form} ${build.periodLabel}')}</title>')
    ..write('<style>')
    ..write(
      '@page{size:A4;margin:14mm 12mm}'
      'body{font-family:"Liberation Sans",Arial,sans-serif;font-size:10pt;'
      'color:#000}'
      'h1{font-size:13pt;margin:0 0 4px}h2{font-size:11pt;margin:14px 0 4px}'
      'h3{font-size:10pt;margin:10px 0 2px}'
      '.meta{margin:2px 0}.note{font-size:8.5pt;color:#333;margin-top:10px}'
      'table{border-collapse:collapse;width:100%;margin-top:4px}'
      'thead{display:table-header-group}tr{page-break-inside:avoid}'
      'th,td{border:1px solid #444;padding:2px 4px;vertical-align:top}'
      'th{background:#eee;font-weight:bold;text-align:left}'
      'td.num{text-align:right;white-space:nowrap}td.tag{font-family:'
      '"Liberation Mono",monospace;font-size:8.5pt}'
      '.err{color:#a00}.warn{color:#7a5a00}',
    )
    ..write('</style></head><body>')
    ..write('<h1>${_esc('${build.form} — ${build.title}')}</h1>');
  void meta(String label, String? value) {
    if (value == null || value.isEmpty) return;
    out.write('<div class="meta"><b>${_esc(label)}:</b> ${_esc(value)}</div>');
  }

  meta('Платник', orgName);
  meta('Код', orgCode);
  meta('Звітний період', build.periodLabel);
  meta('Стан документа', build.state.label);
  meta('Нормативний акт форми', main?.norm);
  for (final f in build.files) {
    out.write(
      '<h2>${_esc('${f.roleLabel}: ${f.form} ${f.title}')}</h2>'
      '<div class="meta"><b>Файл:</b> ${_esc(f.fileName)}</div>',
    );
    // Uses the same layout as «Показники»: the official form's lines by graphs,
    // each of its tables, the fields without a description, and the header
    // details.
    final fig = regFigures(f, forms);
    String text(Object? v, String tag) =>
        regValueText(v, tag: tag, type: f.fieldTypes[tag]);
    final single =
        fig.lines.any((l) => l.byGraph.isEmpty) || fig.graphs.isEmpty;
    if (fig.isEmpty) {
      out.write('<p>Показників немає</p>');
    }
    if (fig.lines.isNotEmpty) {
      out.write('<table><thead><tr><th>Рядок</th><th>Показник</th>');
      for (final g in fig.graphs) {
        out.write('<th>${_esc(regGraphHeading(g))}</th>');
      }
      if (single) out.write('<th>Значення</th><th>Код поля</th>');
      out.write('</tr></thead><tbody>');
      for (final l in fig.lines) {
        out.write('<tr><td>${_esc(l.line)}</td><td>${_esc(l.label)}</td>');
        for (final g in fig.graphs) {
          final c = l.byGraph[g.code];
          out.write(
            '<td class="num">${_esc(c == null ? '' : text(c.value, c.tag))}</td>',
          );
        }
        if (single) {
          final tag = l.tag;
          out.write(
            '<td class="num">${_esc(tag == null ? '' : text(l.value, tag))}</td>'
            '<td class="tag">${_esc(tag ?? '')}</td>',
          );
        }
        out.write('</tr>');
      }
      out.write('</tbody></table>');
    }
    for (final t in fig.tables) {
      out.write('<h3>${_esc(t.title)}</h3>');
      for (final sec in t.sections) {
        if (sec.title.isNotEmpty) {
          out.write('<div class="meta"><b>${_esc(sec.title)}</b></div>');
        }
        out.write('<table><thead><tr><th>№</th>');
        for (final c in t.columns) {
          out.write(
            '<th>${_esc(c.heading)}<br><span class="tag">${_esc(c.tag)}</span></th>',
          );
        }
        out.write('</tr></thead><tbody>');
        for (final r in sec.rows) {
          out.write('<tr><td>$r</td>');
          for (final c in t.columns) {
            out.write(
              '<td class="num">${_esc(text(f.data.rows[c.tag]?[r], c.tag))}</td>',
            );
          }
          out.write('</tr>');
        }
        out.write('</tbody></table>');
      }
    }
    for (final (title, list) in [
      ('Поля без опису бланка', fig.undescribed),
      ('Реквізити', fig.requisites),
    ]) {
      if (list.isEmpty) continue;
      out.write(
        '<h3>${_esc(title)}</h3><table><thead><tr><th>Поле</th>'
        '<th>Значення</th></tr></thead><tbody>',
      );
      for (final u in list) {
        out.write(
          '<tr><td${u.name == u.tag ? ' class="tag"' : ''}>'
          '${_esc(u.name)}</td>'
          '<td class="num">${_esc(text(u.value, u.tag))}</td></tr>',
        );
      }
      out.write('</tbody></table>');
    }
  }
  if (build.issues.isNotEmpty) {
    out.write('<h2>Помилки і попередження</h2><ul>');
    for (final i in build.issues) {
      out.write(
        '<li class="${i.isError ? 'err' : 'warn'}">'
        '${_esc('${i.form} ${i.place}'.trim())}: ${_esc(i.message)}</li>',
      );
    }
    out.write('</ul>');
  }
  out
    ..write(
      '<p class="note">Розшифровка показників для звірки, сформована програмою '
      'chekchek ${_esc(_stamp.format(generatedAt))}. Не є бланком звітності: до '
      'ДПС подається електронний документ у форматі XML (п. 49.4 ПКУ; формат '
      '— наказ Міндоходів від 29.11.2013 № 729), підписаний КЕП.</p>',
    )
    ..write('</body></html>');
  return out.toString();
}

/// A line of the official form on «Показники»: its code, name and values,
/// either one ([value]) or one per graph ([byGraph]).
class RegFigureLine {
  const RegFigureLine({
    required this.line,
    required this.label,
    this.tag,
    this.value,
    this.byGraph = const {},
  });

  final String line;
  final String label;

  /// The tag of a single-value line (for checking it against the XML).
  final String? tag;
  final Object? value;

  /// Graph code → (tag, value) of a line with several graphs.
  final Map<String, ({String tag, Object? value})> byGraph;
}

/// A graph of the lines: its code and name (empty when the form does not
/// name it).
typedef RegFigureGraph = ({String code, String label});

/// Part of a table on the official form: a section with its rows (an empty
/// `title` means the whole table).
typedef RegFigureSection = ({String title, List<int> rows});

/// A file's table on «Показники»: the official form's table with its name,
/// columns (tag and heading «гр. 6 Кількість») and sections; a table of columns
/// without a description has no [id].
class RegFigureTable {
  const RegFigureTable({
    required this.title,
    required this.columns,
    required this.sections,
    this.id,
  });

  final String? id;
  final String title;
  final List<({String tag, String heading})> columns;
  final List<RegFigureSection> sections;
}

/// A file's «Показники» as the official form shows them: the lines in form
/// order (by graphs if the lines have several), each table of the form
/// separately with its name and sections, then whatever has no description yet
/// and the header details.
class RegFigures {
  const RegFigures({
    required this.lines,
    required this.graphs,
    required this.tables,
    required this.undescribed,
    required this.requisites,
  });

  final List<RegFigureLine> lines;

  /// The graphs of [lines], in form order; empty if every line has one value.
  final List<RegFigureGraph> graphs;
  final List<RegFigureTable> tables;

  /// Single fields that the official form's description does not cover: (tag,
  /// value).
  final List<RegFigureField> undescribed;

  /// Header details: (tag, value).
  final List<RegFigureField> requisites;

  bool get isEmpty =>
      lines.isEmpty &&
      tables.isEmpty &&
      undescribed.isEmpty &&
      requisites.isEmpty;
}

/// A field of «Показники» that is on no line of the official form: a detail of
/// the header goes by its name, a field nobody has described yet by its tag.
typedef RegFigureField = ({String tag, String name, Object? value});

/// Lays out the «Показники» of [file] using the description of its official
/// form in [forms].
RegFigures regFigures(RegFile file, List<RegForm> forms) {
  final data = file.data;
  final described = regFieldsOf(forms, data.code);
  final byTag = {for (final f in described) f.tag: f};
  final names = {
    for (final g in regGraphsOf(forms, data.code)) g.code: g.label,
  };
  // lines: grouped by (line, label) in the order of the description
  final lines = <String, RegFigureLine>{};
  final graphs = <String>[];
  for (final f in described) {
    if (f.table != null || !data.values.containsKey(f.tag)) continue;
    final key = '${f.line}\u0000${f.label}';
    final had = lines[key];
    final g = f.graph;
    if (g == null) {
      lines[key] = RegFigureLine(
        line: f.line ?? '',
        label: f.label ?? '',
        tag: f.tag,
        value: data.values[f.tag],
        byGraph: had?.byGraph ?? const {},
      );
    } else {
      if (!graphs.contains(g)) graphs.add(g);
      lines[key] = RegFigureLine(
        line: f.line ?? '',
        label: f.label ?? '',
        tag: had?.tag,
        value: had?.value,
        byGraph: {...?had?.byGraph, g: (tag: f.tag, value: data.values[f.tag])},
      );
    }
  }
  // The graphs in the order the form names them, then the others.
  final ordered = [
    for (final g in names.keys)
      if (graphs.contains(g)) g,
    for (final g in graphs)
      if (!names.containsKey(g)) g,
  ];
  // tables
  final tables = <RegFigureTable>[];
  final shown = <String>{};
  final numbers = data.rowNumbers;
  for (final t in regTablesOf(forms, data.code)) {
    final cols = [
      for (final c in t.columns)
        if (data.rows.containsKey(c)) c,
    ];
    if (cols.isEmpty) continue;
    shown.addAll(cols);
    final rows = [
      for (final r in numbers)
        if (cols.any((c) => data.rows[c]?.containsKey(r) ?? false)) r,
    ];
    tables.add(
      RegFigureTable(
        id: t.id,
        title: t.title,
        columns: [
          for (final c in cols) (tag: c, heading: _columnHeading(byTag[c])),
        ],
        sections: _sections(t, rows, data),
      ),
    );
  }
  final loose = [
    for (final c in regOrdered(forms, data.code, data.rows.keys))
      if (!shown.contains(c)) c,
  ];
  if (loose.isNotEmpty) {
    tables.add(
      RegFigureTable(
        title: 'Таблиця (графи без опису бланка)',
        columns: [
          for (final c in loose)
            (tag: c, heading: regColumnTitle(forms, data.code, c)),
        ],
        sections: [
          (
            title: '',
            rows: [
              for (final r in numbers)
                if (loose.any((c) => data.rows[c]?.containsKey(r) ?? false)) r,
            ],
          ),
        ],
      ),
    );
  }
  final undescribed = <RegFigureField>[];
  final header = <RegFigureField>[];
  for (final t in data.values.keys.toList()..sort()) {
    if (byTag.containsKey(t)) continue;
    final name = file.requisites[t];
    (name != null ? header : undescribed).add((
      tag: t,
      name: name == null || name.isEmpty ? t : name,
      value: data.values[t],
    ));
  }
  return RegFigures(
    lines: lines.values.toList(),
    graphs: [for (final g in ordered) (code: g, label: names[g] ?? '')],
    tables: tables,
    undescribed: undescribed,
    requisites: header,
  );
}

String _columnHeading(RegFieldInfo? f) {
  if (f == null) return '';
  return [?f.place, ?f.label].join(' ');
}

List<RegFigureSection> _sections(
  RegTableInfo t,
  List<int> rows,
  RegFormData data,
) {
  if (t.sections.isEmpty) return [(title: '', rows: rows)];
  final taken = <int>{};
  final out = <RegFigureSection>[];
  for (final s in t.sections) {
    final tag = s.tag;
    if (tag == null) continue;
    final mine = [
      for (final r in rows)
        if (!taken.contains(r) && s.values.contains('${data.rows[tag]?[r]}')) r,
    ];
    taken.addAll(mine);
    out.add((title: s.title, rows: mine));
  }
  final rest = [
    for (final r in rows)
      if (!taken.contains(r)) r,
  ];
  for (final s in t.sections.where((s) => s.tag == null)) {
    out.add((title: s.title, rows: rest));
    return [
      for (final o in out)
        if (o.rows.isNotEmpty) o,
    ];
  }
  if (rest.isNotEmpty) out.add((title: 'Інші рядки', rows: rest));
  return [
    for (final o in out)
      if (o.rows.isNotEmpty) o,
  ];
}

/// The heading of a graph of the lines: «гр. 3» and its name.
String regGraphHeading(RegFigureGraph g) =>
    g.label.isEmpty ? 'гр. ${g.code}' : 'гр. ${g.code} ${g.label}';
