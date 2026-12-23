// The re-closing impact report (`closing.impact.start`): what re-closing the
// closed months would change, computed by the server in a dry run. It compares
// the closing entries of every step and each month's trial balance and VAT
// return against the figures the month was closed with.
import '../../core/format/period.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import 'closing_models.dart';

// The baseline of a month (`ClosingBaseline`) is generated.
export '../../core/models/server_enums.g.dart' show ClosingBaseline;

/// Turnovers and the closing balance (debit − credit) of a leaf account.
class ImpactFigures {
  const ImpactFigures({
    this.turnDr = '0',
    this.turnCr = '0',
    this.balance = '0',
  });

  factory ImpactFigures.fromJson(Object? json) {
    if (json is! Map) return const ImpactFigures();
    final r = JsonReader(asJsonMap(json, 'figures'));
    return ImpactFigures(
      turnDr: r.optDecimal('turnDr') ?? '0',
      turnCr: r.optDecimal('turnCr') ?? '0',
      balance: r.optDecimal('balance') ?? '0',
    );
  }

  final String turnDr;
  final String turnCr;
  final String balance;
}

/// A changed line of the trial balance.
class ImpactTbChange {
  const ImpactTbChange({
    required this.account,
    this.accountName = '',
    this.before = const ImpactFigures(),
    this.after = const ImpactFigures(),
    this.delta = const ImpactFigures(),
  });

  factory ImpactTbChange.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ImpactTbChange(
      account: r.stringOr('account', ''),
      accountName: r.stringOr(r'account$', ''),
      before: ImpactFigures.fromJson(json['before']),
      after: ImpactFigures.fromJson(json['after']),
      delta: ImpactFigures.fromJson(json['delta']),
    );
  }

  final String account;
  final String accountName;
  final ImpactFigures before;
  final ImpactFigures after;
  final ImpactFigures delta;
}

/// A changed closing entry `(Дт, Кт)` of a step.
class ImpactEntryChange {
  const ImpactEntryChange({
    required this.dr,
    required this.cr,
    this.drName = '',
    this.crName = '',
    this.before = '0',
    this.after = '0',
    this.delta = '0',
  });

  factory ImpactEntryChange.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ImpactEntryChange(
      dr: r.stringOr('dr', ''),
      drName: r.stringOr(r'dr$', ''),
      cr: r.stringOr('cr', ''),
      crName: r.stringOr(r'cr$', ''),
      before: r.optDecimal('before') ?? '0',
      after: r.optDecimal('after') ?? '0',
      delta: r.optDecimal('delta') ?? '0',
    );
  }

  final String dr;
  final String drName;
  final String cr;
  final String crName;
  final String before;
  final String after;
  final String delta;
}

/// The changed entries of a closing step.
class ImpactStep {
  const ImpactStep({
    required this.code,
    required this.label,
    this.changes = const [],
  });

  factory ImpactStep.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ImpactStep(
      code: r.stringOr('code', ''),
      label: r.stringOr('label', ''),
      changes: [
        for (final c in r.mapList('changes')) ImpactEntryChange.fromJson(c),
      ],
    );
  }

  final String code;
  final String label;
  final List<ImpactEntryChange> changes;
}

/// A changed line of the VAT return (a month's `vat`; the payable and
/// refundable sums are lines too, with zero bases).
class ImpactVatChange {
  const ImpactVatChange({
    required this.code,
    required this.label,
    this.baseBefore = '0',
    this.baseAfter = '0',
    this.vatBefore = '0',
    this.vatAfter = '0',
  });

  factory ImpactVatChange.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ImpactVatChange(
      code: r.stringOr('code', ''),
      label: r.stringOr('label', ''),
      baseBefore: r.optDecimal('baseBefore') ?? '0',
      baseAfter: r.optDecimal('baseAfter') ?? '0',
      vatBefore: r.optDecimal('vatBefore') ?? '0',
      vatAfter: r.optDecimal('vatAfter') ?? '0',
    );
  }

  final String code;
  final String label;
  final String baseBefore;
  final String baseAfter;
  final String vatBefore;
  final String vatAfter;
}

/// A month's baseline: [ClosingBaseline.parse] with the client's fallback, so
/// an unknown baseline is [ClosingBaseline.closing] (the figures recorded when
/// the month was closed).
ClosingBaseline closingBaselineOf(String? wire) =>
    ClosingBaseline.parse(wire) ?? ClosingBaseline.closing;

/// The impact on one month.
class MonthImpact {
  const MonthImpact({
    required this.period,
    this.label = '',
    this.status = ClosingMonthStatus.closed,
    this.reasons = const [],
    this.baseline = ClosingBaseline.closing,
    this.failed = false,
    this.error,
    this.diagnostics = const [],
    this.steps = const [],
    this.trialBalance = const [],
    this.vat,
    this.unchanged = false,
  });

  factory MonthImpact.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final vat = json['vat'];
    return MonthImpact(
      period: Period.parse(r.requireString('period')),
      label: r.stringOr('label', ''),
      status: closingMonthStatusOf(r.optString('status')),
      reasons: [
        for (final reason in r.mapList('reasons'))
          JsonReader(reason).stringOr('text', ''),
      ],
      baseline: closingBaselineOf(r.optString('baseline')),
      failed: r.boolOr('failed', false),
      error: r.optString('error'),
      diagnostics: [
        for (final d in r.mapList('diagnostics')) Diagnostic.fromJson(d),
      ],
      steps: [for (final s in r.mapList('steps')) ImpactStep.fromJson(s)],
      trialBalance: [
        for (final t in r.mapList('trialBalance')) ImpactTbChange.fromJson(t),
      ],
      vat: vat is List
          ? [
              for (final v in vat)
                if (v is Map) ImpactVatChange.fromJson(asJsonMap(v, 'vat')),
            ]
          : null,
      unchanged: r.boolOr('unchanged', false),
    );
  }

  final Period period;
  final String label;

  /// The month's current status, before the re-closing.
  final ClosingMonthStatus status;

  /// Why the month needs a re-closing, in the server's texts: each norm the
  /// month used whose version changed («Змінилась версія норми «…» з …») and a
  /// change of its other data. Empty if the month is current.
  final List<String> reasons;
  final ClosingBaseline baseline;

  /// The re-closing of the month would fail ([error], [diagnostics]); the
  /// following months are not computed.
  final bool failed;
  final String? error;
  final List<Diagnostic> diagnostics;

  /// The closing steps whose entries change.
  final List<ImpactStep> steps;

  /// The changed lines of the trial balance.
  final List<ImpactTbChange> trialBalance;

  /// The changed lines of the VAT return; `null` if the organization files none
  /// (it is not a VAT payer).
  final List<ImpactVatChange>? vat;

  /// Whether nothing changes in this month.
  final bool unchanged;
}

/// The answer of `closing.impact.start`.
class ClosingImpact {
  const ClosingImpact({
    this.org = '',
    this.from,
    this.to,
    this.upToDate = false,
    this.months = const [],
  });

  factory ClosingImpact.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ClosingImpact(
      org: r.stringOr('org', ''),
      from: Period.tryParse(r.optString('from')),
      to: Period.tryParse(r.optString('to')),
      upToDate: r.boolOr('upToDate', false),
      months: [for (final m in r.mapList('months')) MonthImpact.fromJson(m)],
    );
  }

  /// The organization of the report.
  final String org;

  /// The first and the last month of the range; `null` when no closed
  /// month needs a re-closing.
  final Period? from;
  final Period? to;

  /// Whether no closed month needs a re-closing (and no month was requested).
  final bool upToDate;
  final List<MonthImpact> months;

  /// The impact on [period]; `null` if it is not in the report.
  MonthImpact? month(Period period) {
    for (final m in months) {
      if (m.period == period) return m;
    }
    return null;
  }

  /// The months after [period] that change too.
  List<Period> laterChanged(Period period) => [
    for (final m in months)
      if (m.period.compareTo(period) > 0 && !m.unchanged) m.period,
  ];
}

/// The current position of the trial re-closing of `closing.impact.start`
/// (`closing.impactProgress.get`): the month and the closing step it is
/// running.
class ImpactProgress {
  const ImpactProgress({
    this.period,
    this.month = 0,
    this.months = 0,
    this.done = 0,
    this.steps = 0,
    this.label,
  });

  factory ImpactProgress.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ImpactProgress(
      period: Period.tryParse(r.optString('period')),
      month: r.intOr('month', 0),
      months: r.intOr('months', 0),
      done: r.intOr('done', 0),
      steps: r.intOr('steps', 0),
      label: r.optString('label'),
    );
  }

  /// The month being re-closed; `null` while the run reads the closed months
  /// before it starts.
  final Period? period;

  /// Its place among the months of the run (from 1) and how many there are.
  final int month;
  final int months;

  /// The number of the month's steps done, and their total.
  final int done;
  final int steps;

  /// The step running now.
  final String? label;

  /// The fraction done, 0…1; `null` if not known yet.
  double? get fraction {
    if (months == 0 || steps == 0 || month == 0) return null;
    return ((month - 1) + done / steps) / months;
  }

  /// «Жовтень 2026: крок 12 з 41 — Перевірка зарплати».
  String get text {
    final p = period;
    if (p == null || steps == 0) {
      return 'Готую пробне перезакриття…';
    }
    final step = label;
    final at = step == null
        ? 'кроки виконано, порівнюю результат'
        : 'крок ${done + 1} з $steps — $step';
    final which = months > 1 ? ' (місяць $month з $months)' : '';
    return '${p.label}$which: $at';
  }
}

/// A document whose rows differ after a trial repost (`integrity.repost.start`,
/// run after an update): the program's rules changed in an update since it was
/// posted, so reposting it gives different entries or movements.
class RepostDifference {
  const RepostDifference({
    required this.document,
    this.title = '',
    this.date,
    this.sources = const [],
  });

  factory RepostDifference.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RepostDifference(
      document: r.stringOr('document', ''),
      title: r.stringOr(r'document$', ''),
      date: r.optString('date'),
      sources: r.stringList('sources'),
    );
  }

  final String document;

  /// «Реалізація товарів і послуг РН-000012 від 15.03.2026».
  final String title;

  /// ISO date of the document.
  final String? date;

  /// What differs: `primary` (the document's own entries), a calculator or a
  /// closing step.
  final List<String> sources;
}

/// A document the trial repost refused, with the reason.
class RepostRefusal {
  const RepostRefusal({required this.document, this.message = ''});

  factory RepostRefusal.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RepostRefusal(
      document: r.stringOr('document', ''),
      message: r.stringOr('message', ''),
    );
  }

  final String document;
  final String message;
}

/// The result of `integrity.repost.start {org, from, to}`: the posted documents
/// of a period reposted in a dry run (nothing is saved), and those whose rows
/// would change.
class RepostCheck {
  const RepostCheck({
    this.reposted = 0,
    this.differences = const [],
    this.errors = const [],
  });

  factory RepostCheck.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return RepostCheck(
      reposted: r.intOr('reposted', 0),
      differences: [
        for (final d in r.mapList('differences')) RepostDifference.fromJson(d),
      ],
      errors: [for (final e in r.mapList('errors')) RepostRefusal.fromJson(e)],
    );
  }

  /// How many documents were reposted.
  final int reposted;
  final List<RepostDifference> differences;
  final List<RepostRefusal> errors;
}
