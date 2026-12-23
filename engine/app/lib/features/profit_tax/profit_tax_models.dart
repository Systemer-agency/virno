import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';

/// `profitTax.regime.get`: the regime of the profit tax of a year.
class ProfitTaxRegime {
  const ProfitTaxRegime({
    required this.year,
    this.priorYearIncome,
    this.incomeSource = ClosingIncomeSource.none,
    this.entered,
    this.limit = '40000000',
    this.overLimit = false,
    this.policyPeriod = ProfitTaxPeriod.year,
    this.policyDifferences = false,
    this.period = ProfitTaxPeriod.year,
    this.applyDifferences = false,
    this.overrides = const [],
  });

  factory ProfitTaxRegime.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ProfitTaxRegime(
      year: r.intOr('year', 0),
      priorYearIncome: r.optDecimal('priorYearIncome'),
      incomeSource:
          ClosingIncomeSource.parse(r.optString('incomeSource')) ??
          ClosingIncomeSource.none,
      entered: r.optDecimal('entered'),
      limit: r.optDecimal('limit') ?? '40000000',
      overLimit: r.boolOr('overLimit', false),
      policyPeriod:
          ProfitTaxPeriod.parse(r.optString('policyPeriod')) ??
          ProfitTaxPeriod.year,
      policyDifferences: r.boolOr('policyDifferences', false),
      period:
          ProfitTaxPeriod.parse(r.optString('period')) ?? ProfitTaxPeriod.year,
      applyDifferences: r.boolOr('applyDifferences', false),
      overrides: r.stringList('overrides'),
    );
  }

  final int year;

  /// Income of `year − 1` without indirect taxes; `null` without data.
  final String? priorYearIncome;

  /// Where the income of the previous year comes from.
  final ClosingIncomeSource incomeSource;
  final String? entered;
  final String limit;
  final bool overLimit;
  final ProfitTaxPeriod policyPeriod;
  final bool policyDifferences;

  /// Period in force.
  final ProfitTaxPeriod period;
  final bool applyDifferences;

  /// Where the law overrides the policy (texts for the accountant).
  final List<String> overrides;

  String get incomeSourceLabel => switch (incomeSource) {
    ClosingIncomeSource.entered => 'введено вручну',
    ClosingIncomeSource.ledger => 'за даними обліку (рядок 2280 ф. 2)',
    ClosingIncomeSource.comparatives ||
    ClosingIncomeSource.none => 'немає даних (нове підприємство)',
  };
}

/// Ukrainian label of a profit tax period.
String profitTaxPeriodLabel(ProfitTaxPeriod period) => switch (period) {
  ProfitTaxPeriod.quarter => 'квартал',
  ProfitTaxPeriod.year => 'рік',
};

/// `profitTax.taxLoss.get`: the negative taxable object of previous years.
class TaxLossState {
  const TaxLossState({
    required this.year,
    this.opening = '0',
    this.source = ClosingLossSource.none,
    this.editable = true,
    this.entered,
    this.largeTaxpayer = false,
    this.deducted = '0',
    this.carriedForward,
  });

  factory TaxLossState.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return TaxLossState(
      year: r.intOr('year', 0),
      opening: r.optDecimal('opening') ?? '0',
      source:
          ClosingLossSource.parse(r.optString('source')) ??
          ClosingLossSource.none,
      editable: r.boolOr('editable', true),
      entered: r.optDecimal('entered'),
      largeTaxpayer: r.boolOr('largeTaxpayer', false),
      deducted: r.optDecimal('deducted') ?? '0',
      carriedForward: r.optDecimal('carriedForward'),
    );
  }

  final int year;

  /// Loss not covered on 1 January.
  final String opening;

  /// Entered as an opening balance, from the closed December, or none.
  final ClosingLossSource source;

  /// The value can be entered: December of the previous year is not closed
  /// in the program.
  final bool editable;
  final String? entered;

  /// Large taxpayer: 50 % of the loss reduces the result (ПКУ п. 140.4.4).
  final bool largeTaxpayer;
  final String deducted;
  final String? carriedForward;

  String get sourceLabel => switch (source) {
    ClosingLossSource.opening => 'введено як залишок на початок обліку',
    ClosingLossSource.previousYear =>
      'з декларації за ${year - 1} рік (грудень закрито)',
    ClosingLossSource.none => 'немає',
  };
}
