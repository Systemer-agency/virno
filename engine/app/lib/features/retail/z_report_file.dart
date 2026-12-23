import 'dart:convert';
import 'dart:typed_data';

import '../../core/json.dart';
import '../../core/models/models.dart';

/// The Z-report import file as the client reads it: the text it sends to
/// `retail.zReport.import` as `json`, or why the bytes are not text at all.
///
/// The client does not parse the reports: the preview is the import itself with
/// `dryRun: true` ([ZPreview]). The server reads the file, checks it and totals
/// it, so the preview shows exactly what the import will do (the client adds up
/// no amounts).
class ZReportFile {
  const ZReportFile({required this.text, this.error});

  /// The file as text.
  final String text;

  /// Set when the bytes cannot be sent as the file: empty, too large, not
  /// UTF-8.
  final String? error;

  bool get ok => error == null;
}

/// Larger files are certainly not a few days of Z-reports.
const maxZFileBytes = 10 * 1024 * 1024;

/// Decodes [bytes] (UTF-8, with or without BOM).
ZReportFile readZReportFile(Uint8List bytes) {
  if (bytes.isEmpty) return const ZReportFile(text: '', error: 'Файл порожній');
  if (bytes.length > maxZFileBytes) {
    return const ZReportFile(
      text: '',
      error: 'Файл завеликий: файл Z-звітів має бути не більше 10 МБ',
    );
  }
  String text;
  try {
    text = utf8.decode(bytes);
  } on FormatException {
    return const ZReportFile(
      text: '',
      error:
          'Файл не в кодуванні UTF-8. Вивантажте Z-звіти з сервісу ПРРО у '
          'форматі JSON (UTF-8).',
    );
  }
  if (text.startsWith('﻿')) text = text.substring(1);
  return pastedZReportFile(text, empty: 'Файл порожній');
}

/// The text pasted into «Вставити текст JSON».
ZReportFile pastedZReportFile(
  String text, {
  String empty = 'Вставте JSON із Z-звітами',
}) => text.trim().isEmpty
    ? ZReportFile(text: '', error: empty)
    : ZReportFile(text: text);

/// One Z-report of the file in the preview, as the server read it (an item
/// of `result.created` or `result.skipped` of a dry run).
class ZReportPreview {
  const ZReportPreview({
    required this.index,
    this.date,
    required this.prroFiscalNumber,
    required this.zFiscalNumber,
    this.shiftNumber,
    required this.cash,
    required this.card,
    required this.other,
    required this.returns,
    required this.goods,
    required this.returnGoods,
    this.status,
    this.notes = const [],
  });

  /// [json] is an item of `created`: the document the import creates.
  factory ZReportPreview.created(JsonMap json) {
    final r = JsonReader(json);
    return ZReportPreview._figures(
      r,
      date: r.optString('date'),
      status: DocStatus.parse(r.optString('status')),
      notes: [for (final n in r.notices('problems')) n.line],
    );
  }

  /// [json] is an item of `skipped`: a repeat or an already imported report.
  factory ZReportPreview.skipped(JsonMap json) {
    final r = JsonReader(json);
    final reason = r.optString('reason');
    return ZReportPreview._figures(
      r,
      notes: [
        if (reason != null && reason.isNotEmpty) 'Буде пропущено: $reason',
      ],
    );
  }

  factory ZReportPreview._figures(
    JsonReader r, {
    String? date,
    DocStatus? status,
    List<String> notes = const [],
  }) => ZReportPreview(
    index: r.intOr('index', 0),
    date: date,
    prroFiscalNumber: r.stringOr('prroFiscalNumber', ''),
    zFiscalNumber: r.stringOr('zFiscalNumber', ''),
    shiftNumber: r.optString('shiftNumber'),
    cash: r.stringOr('cash', '0'),
    card: r.stringOr('card', '0'),
    other: r.stringOr('other', '0'),
    returns: r.stringOr('returns', '0'),
    goods: r.intOr('goods', 0),
    returnGoods: r.intOr('returnGoods', 0),
    status: status,
    notes: notes,
  );

  /// Position in the file, from 0.
  final int index;

  /// The document's date as `YYYY-MM-DD`; `null` for a skipped report.
  final String? date;
  final String prroFiscalNumber;
  final String zFiscalNumber;
  final String? shiftNumber;
  final String cash;
  final String card;
  final String other;

  /// Returns of all payment forms.
  final String returns;

  /// Number of sale and return rows.
  final int goods;
  final int returnGoods;

  /// What the import makes of it: posted or a «на розгляд» draft; `null` if
  /// skipped.
  final DocStatus? status;

  /// Why it will be a draft or skipped (the server's words).
  final List<String> notes;
}

/// The totals of the file (`result.totals`): all its reports, created and
/// skipped.
class ZFileTotals {
  const ZFileTotals({
    this.reports = 0,
    this.cash = '0',
    this.card = '0',
    this.other = '0',
    this.returns = '0',
  });

  factory ZFileTotals.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ZFileTotals(
      reports: r.intOr('reports', 0),
      cash: r.stringOr('cash', '0'),
      card: r.stringOr('card', '0'),
      other: r.stringOr('other', '0'),
      returns: r.stringOr('returns', '0'),
    );
  }

  final int reports;
  final String cash;
  final String card;
  final String other;
  final String returns;
}

/// The preview of a file: `retail.zReport.import` with `dryRun: true`
/// (`{dryRun, result: {created, skipped, totals}, …}`).
class ZPreview {
  const ZPreview({this.reports = const [], this.totals = const ZFileTotals()});

  factory ZPreview.fromJson(JsonMap json) {
    final result = JsonReader(JsonReader(json).optMap('result') ?? json);
    final totals = result.optMap('totals');
    return ZPreview(
      reports: [
        for (final j in result.mapList('created')) ZReportPreview.created(j),
        for (final j in result.mapList('skipped')) ZReportPreview.skipped(j),
      ]..sort((a, b) => a.index.compareTo(b.index)),
      totals: totals == null
          ? const ZFileTotals()
          : ZFileTotals.fromJson(totals),
    );
  }

  /// The file's reports, in file order.
  final List<ZReportPreview> reports;
  final ZFileTotals totals;

  /// The reports with a note: drafts and skipped ones.
  int get noted => reports.where((r) => r.notes.isNotEmpty).length;

  /// Whether the import creates anything.
  bool get importsAny => reports.any((r) => r.status != null);
}
