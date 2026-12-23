import '../../core/format/decimal.dart';
import '../../core/format/formatters.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';

/// Direction of a bank statement line.
enum TxDirection {
  incoming,
  outgoing,
  unknown;

  static TxDirection parse(String? wire) => switch (wire?.toLowerCase()) {
    'in' || 'incoming' || 'receipt' || 'credit' => incoming,
    'out' || 'outgoing' || 'payment' || 'debit' => outgoing,
    _ => unknown,
  };

  String get label => switch (this) {
    incoming => 'Надходження',
    outgoing => 'Списання',
    unknown => '—',
  };
}

/// How the server recognized a statement line (`match.kind` of
/// mod-cash: `ownAccount`, `vatTopup`, `tax`, `bankFee`,
/// `currencyPurchase`, `cash`, `salary`, `accountable`, `loan`,
/// `counterparty`, `invoice`, `unknown`, `skipped`).
enum MatchKind {
  counterparty('Контрагент за ЄДРПОУ/IBAN'),
  invoice('Рахунок за номером у призначенні'),
  tax('Податковий платіж'),
  fee('Комісія банку'),
  salary('Виплата зарплати'),
  accountable('Підзвітна особа'),
  loan('Позика або кредит'),
  cash('Готівка: внесення або зняття'),
  ownTransfer('Переказ між власними рахунками'),
  currency('Купівля валюти'),
  seaTopup('Поповнення СЕА ПДВ'),
  skipped('Пропущено'),
  none('Не розпізнано'),
  other('');

  const MatchKind(this.label);

  final String label;

  static MatchKind parse(String? wire) => switch (wire) {
    'counterparty' => counterparty,
    'invoice' => invoice,
    'tax' => tax,
    'bankFee' => fee,
    'salary' => salary,
    'accountable' => accountable,
    'loan' => loan,
    'cash' => cash,
    'ownAccount' => ownTransfer,
    'currencyPurchase' => currency,
    'vatTopup' => seaTopup,
    'skipped' => skipped,
    null || '' || 'unknown' => none,
    _ => other,
  };
}

/// Whether a line is new, already in the books (imported earlier or entered
/// by hand), or not importable.
enum LineStatus {
  fresh('Новий'),
  duplicate('Уже в обліку'),
  skipped('Пропущено');

  const LineStatus(this.label);

  final String label;

  static LineStatus parse(String? wire) => switch (wire) {
    'duplicate' => duplicate,
    'skipped' => skipped,
    _ => fresh,
  };
}

/// Confidence band used for coloring.
enum ConfidenceLevel { high, medium, low, none }

class LineMatch {
  const LineMatch({
    required this.kind,
    required this.rawKind,
    this.docType,
    this.confidence,
    this.reason = '',
    this.operation,
    this.createdCounterparty = false,
  });

  factory LineMatch.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final raw = r.optString('kind');
    return LineMatch(
      kind: MatchKind.parse(raw),
      rawKind: raw ?? '',
      docType: r.optString('docType'),
      confidence: parseConfidence(json['confidence']),
      reason: r.stringOr('reason', ''),
      operation: r.optString(r'operation$'),
      createdCounterparty: r.boolOr('createdCounterparty', false),
    );
  }

  final MatchKind kind;
  final String rawKind;
  final String? docType;

  /// Fraction in `[0, 1]`.
  final Decimal? confidence;
  final String reason;

  /// Business operation of the document to create (`operation$`).
  final String? operation;

  /// The import created a new counterparty for this line.
  final bool createdCounterparty;

  bool get isRecognized => kind != MatchKind.none && kind != MatchKind.skipped;

  String get kindLabel => kind == MatchKind.other ? rawKind : kind.label;

  /// `95 %`.
  String get confidenceText => Fmt.percent(confidence, scale: 0);

  ConfidenceLevel get level {
    final c = confidence;
    if (!isRecognized || c == null || c.isZero) return ConfidenceLevel.none;
    if (c >= Decimal.parse('0.9')) return ConfidenceLevel.high;
    if (c >= Decimal.parse('0.6')) return ConfidenceLevel.medium;
    return ConfidenceLevel.low;
  }
}

/// Confidence of a match as a fraction clamped to `[0, 1]`; `null` if absent or
/// not a number. mod-cash sends whole percentages (`0`–`100`, JSON integers);
/// fractional numbers and strings up to `1` are read as fractions (`0.95`,
/// `"0.8"`), larger ones as percentages (`"62.5"`).
Decimal? parseConfidence(Object? value) {
  if (value == null) return null;
  final d = Decimal.tryParse(value.toString());
  if (d == null || d.isNegative) return null;
  final one = Decimal.fromInt(1);
  if (d <= one && value is! int) return d;
  final hundred = Decimal.fromInt(100);
  if (d <= hundred) {
    // Percent → fraction with enough precision for display.
    return d.rescale(2).movePoint(-2);
  }
  return one;
}

/// One parsed line of a statement (`cash.bankStatement.preview`).
class StatementLine {
  const StatementLine({
    required this.index,
    required this.date,
    required this.amount,
    required this.direction,
    required this.counterparty,
    required this.purpose,
    required this.number,
    required this.match,
    this.status = LineStatus.fresh,
    this.duplicateOf,
    this.duplicateOfRepr,
    this.counterpartyId,
  });

  factory StatementLine.fromJson(int index, JsonMap json) {
    final r = JsonReader(json);
    final amount = r.optDecimal('amount') ?? '0';
    Decimal.parse(amount);
    return StatementLine(
      index: r.optInt('index') ?? index,
      status: LineStatus.parse(r.optString('status')),
      duplicateOf: r.optString('duplicateOf'),
      duplicateOfRepr: r.optString(r'duplicateOf$'),
      date: r.stringOr('date', ''),
      amount: amount,
      direction: TxDirection.parse(r.optString('direction')),
      counterparty: _counterpartyText(r),
      counterpartyId: switch (r.optString('counterparty')) {
        final id? when _uuid.hasMatch(id) => id,
        _ => null,
      },
      purpose: r.optString('purpose') ?? '',
      number: r.optString('number') ?? '',
      match: LineMatch.fromJson(r.mapOr('match')),
    );
  }

  /// Position in the file, 1-based.
  final int index;
  final String date;
  final String amount;
  final TxDirection direction;
  final String counterparty;

  /// The database counterparty the line was matched to, if any.
  final String? counterpartyId;
  final String purpose;
  final String number;
  final LineMatch match;
  final LineStatus status;

  /// Document that already reflects a duplicate line, and its name.
  final String? duplicateOf;
  final String? duplicateOfRepr;

  /// The import will create a document for this line.
  bool get willImport => status == LineStatus.fresh;

  /// `Новий`, `Уже в обліку: Надходження … ` or `Пропущено`.
  String get statusText => switch (status) {
    LineStatus.duplicate when (duplicateOfRepr ?? '').isNotEmpty =>
      'Уже в обліку: $duplicateOfRepr',
    _ => status.label,
  };
}

final _uuid = RegExp(
  r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
  caseSensitive: false,
);

/// Prefers the `counterparty$` representation; never shows a bare id.
String _counterpartyText(JsonReader r) {
  for (final key in const [r'counterparty$', 'counterpartyName']) {
    final v = r.optString(key);
    if (v != null && v.isNotEmpty) return v;
  }
  final raw = r.optString('counterparty');
  if (raw == null || _uuid.hasMatch(raw)) return '';
  return raw;
}

/// The counts in the preview header and the totals from the server
/// (`summary.totalIn` / `summary.totalOut` of `cash.bankStatement.preview`):
/// they cover the account's lines that are imported and leave out a line
/// repeated in the file.
class StatementSummary {
  StatementSummary(List<StatementLine> lines, ServerStatementSummary? server)
    : count = lines.length,
      recognized = lines.where((l) => l.match.isRecognized).length,
      incoming = server?.totalIn,
      outgoing = server?.totalOut;

  final int count;
  final int recognized;

  /// `null` if the server gave no summary.
  final String? incoming;
  final String? outgoing;

  /// Share of recognized lines in whole percent (rounded half up).
  int get recognizedPercent =>
      count == 0 ? 0 : ((recognized * 200 + count) ~/ (2 * count));
}

/// Line that the server did not import.
class SkippedLine {
  const SkippedLine({required this.reason, this.line});

  factory SkippedLine.fromJson(Object? json) {
    if (json is Map) {
      final r = JsonReader(asJsonMap(json));
      return SkippedLine(
        reason: r.optString('reason') ?? r.optString('message') ?? '',
        line: r.optInt('line') ?? r.optInt('index'),
      );
    }
    return SkippedLine(reason: json?.toString() ?? '');
  }

  final String reason;
  final int? line;
}

/// `summary` of `cash.bankStatement.preview` / `cash.bankStatement.import`: file
/// header data and counts computed by the server.
class ServerStatementSummary {
  const ServerStatementSummary({
    this.iban = '',
    this.currency = '',
    this.encoding = '',
    this.periodFrom,
    this.periodTo,
    this.openingBalance,
    this.closingBalance,
    this.totalIn,
    this.totalOut,
    this.documents = 0,
    this.fresh = 0,
    this.duplicates = 0,
    this.recognized = 0,
  });

  factory ServerStatementSummary.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ServerStatementSummary(
      iban: r.stringOr('iban', ''),
      currency: r.stringOr('currency', ''),
      encoding: r.stringOr('encoding', ''),
      periodFrom: r.optString('periodFrom'),
      periodTo: r.optString('periodTo'),
      openingBalance: r.optDecimal('openingBalance'),
      closingBalance: r.optDecimal('closingBalance'),
      totalIn: r.optDecimal('totalIn'),
      totalOut: r.optDecimal('totalOut'),
      documents: r.intOr('documents', 0),
      fresh: r.intOr('new', 0),
      duplicates: r.intOr('duplicates', 0),
      recognized: r.intOr('recognized', 0),
    );
  }

  final String iban;
  final String currency;
  final String encoding;
  final String? periodFrom;
  final String? periodTo;
  final String? openingBalance;
  final String? closingBalance;

  /// Receipts and payments of the lines that are imported (the account's
  /// lines, a line repeated in the file left out).
  final String? totalIn;
  final String? totalOut;

  /// Payment documents in the file.
  final int documents;

  /// Lines that will be imported (neither duplicates nor skipped).
  final int fresh;
  final int duplicates;

  /// New lines recognized with at least medium confidence.
  final int recognized;
}

/// Result of `cash.bankStatement.preview`: lines, server summary and checks of the
/// file against the ledger (balances, account, period lock).
class StatementPreview {
  const StatementPreview({
    required this.lines,
    this.summary,
    this.checks = const [],
  });

  factory StatementPreview.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final lines = r.mapList('lines');
    return StatementPreview(
      lines: [
        for (var i = 0; i < lines.length; i++)
          StatementLine.fromJson(i + 1, lines[i]),
      ],
      summary: switch (r.optMap('summary')) {
        final JsonMap m => ServerStatementSummary.fromJson(m),
        null => null,
      },
      checks: [for (final c in r.mapList('checks')) Diagnostic.fromJson(c)],
    );
  }

  final List<StatementLine> lines;
  final ServerStatementSummary? summary;
  final List<Diagnostic> checks;
}

/// A line whose draft could not be saved or posted during the import.
class ImportError {
  const ImportError({required this.message, this.line, this.docId});

  factory ImportError.fromJson(Object? json) {
    if (json is Map) {
      final r = JsonReader(asJsonMap(json));
      return ImportError(
        message: r.optString('message') ?? r.optString('reason') ?? '',
        line: r.optInt('index') ?? r.optInt('line'),
        docId: r.optString('docId'),
      );
    }
    return ImportError(message: json?.toString() ?? '');
  }

  final String message;
  final int? line;

  /// Saved draft that failed to post, if any.
  final String? docId;
}

/// Result of `cash.bankStatement.import`: what the import wrote. What the
/// lines were recognized as is `cash.bankStatement.preview`, read again
/// after the import.
class ImportResult {
  const ImportResult({
    required this.created,
    required this.skipped,
    this.posted = const [],
    this.counterparties = const [],
    this.errors = const [],
  });

  factory ImportResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ImportResult(
      created: r.stringList('created'),
      posted: r.stringList('posted'),
      counterparties: r.stringList('counterparties'),
      skipped: [for (final s in r.list('skipped')) SkippedLine.fromJson(s)],
      errors: [for (final e in r.list('errors')) ImportError.fromJson(e)],
    );
  }

  /// Ids of the created drafts.
  final List<String> created;

  /// Ids of the created documents that were also posted.
  final List<String> posted;

  /// Ids of the counterparties the import created.
  final List<String> counterparties;
  final List<SkippedLine> skipped;
  final List<ImportError> errors;
}

/// The client-bank file from `cash.bankPayments.export`: its bytes in the
/// file's encoding (base64 in the API), the name to save them under, the
/// payment instructions included and the warnings (a document exported before,
/// a payee without an account).
class PaymentsExport {
  const PaymentsExport({
    required this.fileName,
    required this.content,
    required this.encoding,
    required this.count,
    this.documents = const [],
    this.warnings = const [],
  });

  factory PaymentsExport.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return PaymentsExport(
      fileName: r.stringOr('fileName', 'payments.txt'),
      content: r.stringOr('content', ''),
      encoding: r.stringOr('encoding', ''),
      count: r.list('documents').length,
      documents: [
        for (final d in r.mapList('documents'))
          ?JsonReader(d).optString('document'),
      ],
      warnings: r.notices('warnings'),
    );
  }

  final String fileName;

  /// The bytes of the file, base64.
  final String content;
  final String encoding;

  /// How many payment instructions went in.
  final int count;

  /// The payment instructions in the file, which
  /// `cash.bankPayments.setExported` marks once the file is saved.
  final List<String> documents;

  /// The notices of the catalogue `cash`, each naming its document in its
  /// text, with why and what to do.
  final List<ServerNotice> warnings;
}
