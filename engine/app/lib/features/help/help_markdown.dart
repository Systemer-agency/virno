import 'package:yaml/yaml.dart';

import '../../core/json.dart';
import 'help_models.dart';

/// Parses a page of «Можливості програми» (`engine/docs/help/NN-<id>.md`): the
/// YAML front matter, headings with explicit anchors
/// `{#doc-trade.sales_invoice}` and the Markdown between them.
///
/// [indexMeta] (from `/help/index.json`) fills what the front matter lacks.
HelpDocument parseHelpDocument(
  String id,
  String raw, {
  HelpPageMeta? indexMeta,
}) {
  final (front, body) = splitFrontMatter(raw.replaceAll('\r\n', '\n'));
  final base = indexMeta ?? HelpPageMeta(id: id, title: id);
  final fromFront = front == null ? null : _metaFromFrontMatter(id, front);
  final meta = fromFront == null ? base : fromFront.merge(base);
  final blocks = splitBlocks(stripComments(body));
  return HelpDocument(
    meta: HelpPageMeta(
      id: meta.id,
      title: meta.title,
      section: meta.section,
      order: meta.order,
      status: meta.status,
      orgKinds: meta.orgKinds,
      keywords: meta.keywords,
      modules: meta.modules,
      headings: [
        for (final b in blocks)
          if (b.heading != null) b.heading!,
      ],
    ),
    blocks: blocks,
  );
}

/// `(front matter, rest)`; the front matter is `null` when the page has none.
(String?, String) splitFrontMatter(String raw) {
  if (!raw.startsWith('---\n')) return (null, raw);
  final end = raw.indexOf('\n---', 4);
  if (end < 0) return (null, raw);
  final afterMarker = raw.indexOf('\n', end + 4);
  final rest = afterMarker < 0 ? '' : raw.substring(afterMarker + 1);
  return (raw.substring(4, end), rest);
}

HelpPageMeta? _metaFromFrontMatter(String id, String yaml) {
  Object? doc;
  try {
    doc = loadYaml(yaml);
  } on YamlException {
    return null;
  }
  if (doc is! Map) return null;
  final json = <String, Object?>{
    for (final e in doc.entries) e.key.toString(): _plain(e.value),
  };
  json['id'] = json['id']?.toString() ?? id;
  return HelpPageMeta.fromJson(json);
}

Object? _plain(Object? v) => switch (v) {
  final YamlList l => [for (final e in l) _plain(e)],
  final YamlMap m => {
    for (final e in m.entries) e.key.toString(): _plain(e.value),
  },
  _ => v,
};

final _autoMarker = RegExp(r'<!--\s*auto:([a-zA-Z]+)\s*-->');
final _comment = RegExp(r'<!--[\s\S]*?-->');

/// Removes HTML comments except the automatic appendix markers
/// (`<!-- auto:documents -->`), which [expandAutoMarkers] replaces.
String stripComments(String markdown) => markdown.replaceAllMapped(
  _comment,
  (m) => _autoMarker.hasMatch(m[0]!) ? m[0]! : '',
);

final _heading = RegExp(r'^(#{1,6})\s+(.*?)\s*$');
final _explicitAnchor = RegExp(r'\s*\{#([^}\s]+)\}\s*$');
final _fence = RegExp(r'^\s*(```|~~~)');

/// Splits Markdown at headings (outside code fences). Every heading gets an
/// anchor: the explicit `{#id}` or a slug of its text, unique on the page.
List<HelpBlock> splitBlocks(String markdown) {
  final blocks = <HelpBlock>[];
  final used = <String>{};
  HelpHeading? current;
  final buf = StringBuffer();
  var inFence = false;

  void flush() {
    final body = buf.toString().trim();
    if (current != null || body.isNotEmpty) {
      blocks.add(HelpBlock(heading: current, body: body));
    }
    buf.clear();
  }

  for (final line in markdown.split('\n')) {
    if (_fence.hasMatch(line)) inFence = !inFence;
    final m = inFence ? null : _heading.firstMatch(line);
    if (m == null) {
      buf.writeln(line);
      continue;
    }
    flush();
    var text = m[2]!.replaceAll(RegExp(r'\s+#+$'), '');
    String anchor;
    final explicit = _explicitAnchor.firstMatch(text);
    if (explicit != null) {
      anchor = explicit[1]!;
      text = text.substring(0, explicit.start).trimRight();
    } else {
      anchor = headingSlug(text);
    }
    var unique = anchor;
    for (var i = 2; used.contains(unique); i++) {
      unique = '$anchor-$i';
    }
    used.add(unique);
    current = HelpHeading(level: m[1]!.length, text: text, anchor: unique);
  }
  flush();
  return blocks;
}

/// A heading's text as it is read: without the code and emphasis marks (a rule
/// in the book has a heading like `` `trade/sale-advance` ``).
String helpHeadingLabel(String text) => text.replaceAll(RegExp(r'[`*]'), '');

/// Anchor of a heading without an explicit `{#id}`: lower-case words
/// joined with `-` (letters of any script are kept).
String headingSlug(String text) {
  final words = text
      .toLowerCase()
      .replaceAll(RegExp('[ʼ’\'`]'), '')
      .split(RegExp(r'[^\p{L}\p{N}_]+', unicode: true))
      .where((w) => w.isNotEmpty);
  final slug = words.join('-');
  return slug.isEmpty ? 'section' : slug;
}

final _link = RegExp(r'!?\[([^\]]*)\]\([^)]*\)');
final _tableRule = RegExp(r'^\s*\|?\s*:?-{2,}');

/// Markdown → plain text for search and snippets: link targets, `*` and `` ` ``
/// emphasis, table rules and block markers are dropped. `_` stays, because it
/// is part of codes (`sales_invoice`); `helpTokens` strips it from the ends of
/// a word (as the server's `help.search` does). Each source line stays one
/// line.
String markdownToPlain(String markdown) {
  final out = <String>[];
  for (var line in markdown.split('\n')) {
    if (_fence.hasMatch(line) || _tableRule.hasMatch(line)) continue;
    if (_autoMarker.hasMatch(line)) continue;
    line = line
        .replaceAllMapped(_link, (m) => m[1]!)
        .replaceAll(RegExp(r'^\s*(>+|[-*+]|\d+[.)])\s+'), '')
        .replaceAll(RegExp(r'[*`]+'), '')
        .replaceAll('|', ' ')
        .replaceAll(RegExp(r'\s+'), ' ')
        .trim();
    if (line.isNotEmpty) out.add(line);
  }
  return out.join('\n');
}

/// Row of an automatic appendix table.
typedef AutoRow = ({String code, String label, String note});

/// Replaces `<!-- auto:documents -->`, `<!-- auto:reports -->` and
/// `<!-- auto:printForms -->` with tables built from the server metadata of the
/// page's modules, so the lists never fall behind the code even if the text was
/// not updated.
String expandAutoMarkers(
  String markdown, {
  required List<AutoRow> Function(String kind) rows,
  bool showCodes = false,
}) => markdown.replaceAllMapped(_autoMarker, (m) {
  final kind = m[1]!;
  final (title, header, note) = switch (kind) {
    'documents' => ('Документи модуля', 'Документ', 'Проведення'),
    'reports' => ('Звіти модуля', 'Звіт', 'Розділ'),
    'printForms' => ('Друк документів модуля', 'Документ', 'Друк'),
    _ => ('', '', ''),
  };
  if (title.isEmpty) return '';
  final list = rows(kind);
  if (list.isEmpty) return '_$title: немає даних у метаданих сервера._';
  final b = StringBuffer()
    ..writeln('**$title** (з метаданих сервера)')
    ..writeln()
    ..writeln(showCodes ? '| $header | $note | Код |' : '| $header | $note |')
    ..writeln(showCodes ? '|---|---|---|' : '|---|---|');
  for (final r in list) {
    final label = _cell(r.label);
    final n = _cell(r.note);
    b.writeln(showCodes ? '| $label | $n | `${r.code}` |' : '| $label | $n |');
  }
  return b.toString();
});

String _cell(String s) => s.replaceAll('|', '/');

/// Parses `synonyms.yaml`: `ПН: податкова накладна` or a list of
/// expansions; keys and values are kept as written.
Map<String, String> parseSynonyms(String yaml) {
  Object? doc;
  try {
    doc = loadYaml(yaml);
  } on YamlException {
    return const {};
  }
  if (doc is! Map) return const {};
  final out = <String, String>{};
  for (final e in doc.entries) {
    final v = e.value;
    final text = v is YamlList ? v.map((x) => '$x').join(' ') : v?.toString();
    if (text != null && text.isNotEmpty) out[e.key.toString()] = text;
  }
  return out;
}

/// Parses `/help/index.json`; both a bare array and `{pages:[…]}` work.
List<HelpPageMeta> parseHelpIndex(Object? json) {
  final list = json is Map ? asJsonMap(json)['pages'] : json;
  final pages = [
    for (final p in asJsonList(list, 'help index'))
      HelpPageMeta.fromJson(asJsonMap(p)),
  ]..sort((a, b) => a.order.compareTo(b.order));
  return pages;
}

final _copyLink = RegExp(r'!?\[([^\]]*)\]\([^)]*\)');
final _copyEmphasis = RegExp(
  r'\*\*|__|(?<![\w*])\*(?!\s)|(?<!\s)\*(?![\w*])|`',
);
final _copyRule = RegExp(r'^\s*\|?\s*:?-{2,}');
final _copyHeading = RegExp(r'^#{1,6}\s+(.*?)(\s*\{#[^}]*\})?\s*$');

/// Markdown of a page or a rule → plain text to paste elsewhere: headings and
/// paragraphs are separated by an empty line, a table row is a line with
/// tab-separated cells (so a table pastes into a sheet), a list item keeps its
/// marker («- », «1. »), and a quote loses «>»; a link becomes its text, and
/// emphasis and code marks are removed.
String markdownToCopyText(String markdown) {
  final out = <String>[];
  var fenced = false;
  void blank() {
    if (out.isNotEmpty && out.last.isNotEmpty) out.add('');
  }

  String inline(String s) => s
      .replaceAllMapped(_copyLink, (m) => m[1]!)
      .replaceAll(_copyEmphasis, '')
      .replaceAll(RegExp(r'<!--.*?-->'), '')
      .trim();

  for (final raw in markdown.replaceAll('\r\n', '\n').split('\n')) {
    if (_fence.hasMatch(raw)) {
      fenced = !fenced;
      continue;
    }
    if (fenced) {
      out.add(raw);
      continue;
    }
    final line = raw.trimRight();
    if (line.trim().isEmpty) {
      blank();
      continue;
    }
    if (_copyHeading.firstMatch(line) case final h?) {
      blank();
      out
        ..add(inline(h[1]!))
        ..add('');
      continue;
    }
    if (_copyRule.hasMatch(line) && line.contains('-')) continue;
    final t = line.trimLeft();
    if (t.startsWith('|')) {
      var cells = t.substring(1);
      if (cells.endsWith('|')) cells = cells.substring(0, cells.length - 1);
      out.add(cells.split('|').map(inline).join('\t'));
      continue;
    }
    final quote = RegExp(r'^>+\s?').firstMatch(t);
    final text = quote == null ? line : t.substring(quote.end);
    if (text.trim().isEmpty) {
      blank();
      continue;
    }
    final lead = RegExp(r'^\s*').firstMatch(text)![0]!;
    out.add('$lead${inline(text)}');
  }
  while (out.isNotEmpty && out.last.isEmpty) {
    out.removeLast();
  }
  return out.join('\n');
}

/// A run of a page body: a table, or the text between tables.
typedef MarkdownRun = ({String markdown, bool table});

/// Cuts [markdown] into runs: each table (its lines that start with `|`,
/// outside a fenced block) is a separate run, and the text between tables is
/// one run; empty runs are dropped. A table is rendered separately so that it
/// can carry «Копіювати таблицю» (`HelpTable`).
List<MarkdownRun> tableRuns(String markdown) {
  final out = <MarkdownRun>[];
  final buf = <String>[];
  var table = false;
  var fenced = false;
  void flush() {
    final text = buf.join('\n').trim();
    if (text.isNotEmpty) out.add((markdown: text, table: table));
    buf.clear();
  }

  for (final line in markdown.split('\n')) {
    if (_fence.hasMatch(line)) fenced = !fenced;
    final isTable = !fenced && line.trimLeft().startsWith('|');
    if (isTable != table) {
      flush();
      table = isTable;
    }
    buf.add(line);
  }
  flush();
  return out;
}

/// [blocks] back as Markdown: each heading with its level, then its body.
String blocksToMarkdown(Iterable<HelpBlock> blocks) => [
  for (final b in blocks) ...[
    if (b.heading case final h?) '${'#' * h.level} ${h.text}',
    if (b.body.isNotEmpty) b.body,
  ],
].join('\n\n');

/// The section of [blocks] that contains the block [at]: from the nearest
/// heading at or before it whose level is no deeper than [level] (a rule of the
/// book is `##`; a `#` heading starts no section) to the next heading of that
/// level or higher. `null` if there is no such heading before it (the text
/// before the first one).
List<HelpBlock>? sectionAt(List<HelpBlock> blocks, int at, {int level = 2}) {
  var start = -1;
  for (var i = at.clamp(0, blocks.length - 1); i >= 0; i--) {
    final h = blocks[i].heading;
    if (h != null && h.level <= level && h.level >= 2) {
      start = i;
      break;
    }
  }
  if (start < 0) return null;
  final own = blocks[start].heading!.level;
  var end = start + 1;
  while (end < blocks.length &&
      !(blocks[end].heading != null && blocks[end].heading!.level <= own)) {
    end++;
  }
  return blocks.sublist(start, end);
}
