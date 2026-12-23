import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/format/period.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';

/// Code of the periodic record of the resident status.
const diiaCityStatusRegister = 'diia_city_status';

/// Profit tax regimes of a resident (`PROFIT_REGIMES` of the engine).
final profitRegimeGeneral = ProfitRegime.general.wire;
final profitRegimeSpecial = ProfitRegime.special.wire;

/// The document «Операція з виведення капіталу (Дія Сіті)».
const capitalWithdrawalType = 'closing.capital_withdrawal';

/// The report «Дія Сіті: контроль ліміту 240 000 €».
const diiaCityLimitReport = 'payroll.diia_city_limit';

/// The report «Дія Сіті: звіт про відповідність вимогам (дані для Мінцифри)»
/// (ст. 13 Закону № 1667-IX).
const diiaCityAnnualReport = 'payroll.diia_city_annual';

/// One record of `diia_city_status` (`org.diiaCityStatus.get`, `statusHistory`).
class DiiaCityStatus {
  const DiiaCityStatus({
    required this.validFrom,
    required this.resident,
    required this.statusDate,
    required this.profitRegime,
    required this.qualifiedIncomeOk,
    this.startup = false,
    this.defenceCity = false,
    this.isResident = false,
  });

  factory DiiaCityStatus.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return DiiaCityStatus(
      validFrom: r.optString('validFrom'),
      resident: r.boolOr('resident', false),
      statusDate: r.optString('statusDate'),
      profitRegime: r.stringOr('profitRegime', profitRegimeGeneral),
      qualifiedIncomeOk: r.boolOr('qualifiedIncomeOk', false),
      startup: r.boolOr('startup', false),
      defenceCity: r.boolOr('defenceCity', false),
      isResident: r.boolOr('isResident', false),
    );
  }

  /// The record's start date (`null` if the organization has no record).
  final String? validFrom;
  final bool resident;
  final String? statusDate;
  final String profitRegime;
  final bool qualifiedIncomeOk;

  /// The status was acquired under ч. 3 ст. 5 Закону № 1667-IX: only such a
  /// resident has the transition period.
  final bool startup;

  /// The resident is a resident of Дефенс Сіті too: no preferential PDFO
  /// and ESV (Закон № 4577-IX).
  final bool defenceCity;

  /// Only from `org.diiaCityStatus.get`: whether the status is acquired on the
  /// requested date.
  final bool isResident;

  bool get special => profitRegime == profitRegimeSpecial;

  /// The record as `org.diiaCityStatus.set` params (without `org`): all of its
  /// values, including the flags that are off.
  JsonMap toParams() => {
    'validFrom': validFrom,
    'resident': resident,
    if (resident) 'statusDate': statusDate,
    'profitRegime': resident ? profitRegime : profitRegimeGeneral,
    'qualifiedIncomeOk': resident && qualifiedIncomeOk,
    'startup': resident && startup,
    'defenceCity': resident && defenceCity,
  };
}

/// What a new status record means for the accountant: the three events of the
/// Дія Сіті resident register.
enum DiiaCityEvent {
  /// The organization is entered in the register.
  acquire('Набуття статусу резидента'),

  /// The resident moves to (or leaves) the special profit tax regime (п. 141.10
  /// ПКУ).
  regime('Зміна режиму податку на прибуток'),

  /// The entry is excluded from the register.
  loss('Втрата статусу резидента');

  const DiiaCityEvent(this.label);

  final String label;

  /// The event a saved [record] reads as, after [previous] (or none).
  static DiiaCityEvent of(DiiaCityStatus record, DiiaCityStatus? previous) {
    if (!record.resident) return loss;
    if (previous != null && previous.resident) return regime;
    return acquire;
  }
}

/// A month in the register `payroll.diia_city_compliance`
/// (`payroll.diiaCityCompliance.get`), computed by the closing step or set
/// manually.
class DiiaCityCompliance {
  const DiiaCityCompliance({
    required this.period,
    required this.checked,
    required this.manual,
    required this.comment,
    required this.payTotal,
    required this.specialists,
    required this.eurRate,
    required this.avgPayEur,
    required this.accruedTotal,
    required this.avgAccruedEur,
    required this.avgPaidOk,
    required this.avgAccruedOk,
    required this.avgPayOk,
    required this.headcountOk,
    required this.transition,
    required this.compliant,
    this.esvMinimum,
    required this.surcharge,
    required this.esvSurcharge,
    required this.persons,
    this.taxDebt = false,
    this.taxDebtComment = '',
    this.accountingStart,
    this.preliminary = false,
    this.warnings = const [],
    this.missing = const [],
  });

  /// [json] is the response of `payroll.diiaCityCompliance.get`: the values of
  /// the month's record plus `checked` and `accountingStart`; a record without
  /// `checked` (the response of `payroll.diiaCityCompliance.set`) is a checked
  /// month. The response of `payroll.diiaCityCompliance.preview`
  /// (`preliminary: true`) is the record the closing would write from the books
  /// as they are now, with the step's warnings and the gaps in the books: a
  /// month not checked yet, with preliminary values.
  factory DiiaCityCompliance.fromJson(Period period, Object? json) {
    final start = json is Map ? json['accountingStart']?.toString() : null;
    // Reads the accountant's tax debt mark, which a month not checked yet can
    // also have.
    final mark = json is Map && json['taxDebtMark'] is Map
        ? JsonReader(asJsonMap(json['taxDebtMark']))
        : null;
    final taxDebt = mark?.boolOr('taxDebt', false) ?? false;
    final taxDebtComment = mark?.stringOr('comment', '') ?? '';
    final preliminary = json is Map && json['preliminary'] == true;
    if (json is! Map || (json['checked'] == false && !preliminary)) {
      return DiiaCityCompliance(
        period: period,
        checked: false,
        manual: false,
        comment: '',
        payTotal: null,
        specialists: null,
        eurRate: null,
        avgPayEur: null,
        accruedTotal: null,
        avgAccruedEur: null,
        avgPaidOk: null,
        avgAccruedOk: null,
        avgPayOk: null,
        headcountOk: null,
        transition: false,
        compliant: null,
        surcharge: null,
        esvSurcharge: null,
        persons: const [],
        taxDebt: taxDebt,
        taxDebtComment: taxDebtComment,
        accountingStart: start,
      );
    }
    final r = JsonReader(asJsonMap(json));
    bool? flag(String k) => r.has(k) ? r.boolOr(k, false) : null;
    return DiiaCityCompliance(
      period: period,
      checked: !preliminary,
      preliminary: preliminary,
      // The warnings and errors of the step: what puts the month at risk (its
      // notes repeat the row).
      warnings: [
        for (final d
            in r.has('diagnostics') ? r.mapList('diagnostics') : <JsonMap>[])
          if (DiagnosticSeverity.parse(JsonReader(d).optString('severity')) !=
              DiagnosticSeverity.info)
            ?JsonReader(d).optString('message'),
      ],
      missing: r.has('missing') ? r.stringList('missing') : const [],
      manual: r.boolOr('manual', false),
      comment: r.stringOr('comment', ''),
      payTotal: r.optDecimal('payTotal'),
      specialists: r.optDecimal('specialists'),
      eurRate: r.optDecimal('eurRate'),
      avgPayEur: r.optDecimal('avgPayEur'),
      accruedTotal: r.optDecimal('accruedTotal'),
      avgAccruedEur: r.optDecimal('avgAccruedEur'),
      avgPaidOk: flag('avgPaidOk'),
      avgAccruedOk: flag('avgAccruedOk'),
      avgPayOk: flag('avgPayOk'),
      headcountOk: flag('headcountOk'),
      transition: r.boolOr('transition', false),
      compliant: flag('compliant'),
      esvMinimum: flag('esvMinimum'),
      surcharge: r.optDecimal('surcharge'),
      esvSurcharge: r.optDecimal('esvSurcharge'),
      persons: [
        for (final p in r.has('persons') ? r.mapList('persons') : <JsonMap>[])
          DiiaCityPersonSurcharge.fromJson(p),
      ],
      taxDebt: taxDebt,
      taxDebtComment: taxDebtComment,
      accountingStart: start,
    );
  }

  final Period period;

  /// `false` means the month has no record: it has not been checked yet.
  final bool checked;

  /// The values are a preliminary assessment of a month not closed yet
  /// (`payroll.diiaCityCompliance.preview`): the closing step's calculation on
  /// the books as they are now, with nothing posted.
  final bool preliminary;

  /// For a preliminary assessment: the closing step's warnings and errors on
  /// the books as they are now, and what the month's books still lack.
  final List<String> warnings;
  final List<String> missing;

  /// The preliminary assessment has the requirement flags (the month has
  /// preferential accruals and the euro rate).
  bool get assessed => preliminary && (compliant != null || avgPayOk != null);

  /// The organization's first day of accounting (`YYYY-MM-DD`, by the server's
  /// closing rule in `payroll.diiaCityCompliance.get → accountingStart`), when
  /// known.
  final String? accountingStart;

  /// The month precedes the start of accounting, so the program has nothing to
  /// check in it (the same «до початку обліку» as in the closing).
  bool get beforeStart {
    final start = DateTime.tryParse(accountingStart ?? '');
    return start != null && period.lastDay.isBefore(start);
  }

  /// The record was set by the accountant (data of Мінцифри).
  final bool manual;
  final String comment;

  /// The preferential pay paid in the month before the taxes are withheld.
  final String? payTotal;

  /// The average number of the specialists (Інструкція № 286), «9.16».
  final String? specialists;
  final String? eurRate;

  /// The average pay by the payments of the month, euro (п. 12 ч. 1 ст. 1
  /// Закону № 1667-IX).
  final String? avgPayEur;

  /// The preferential accruals of the month and the average by them, euro:
  /// the requirement of 1 200 € is assessed by them.
  final String? accruedTotal;
  final String? avgAccruedEur;

  /// Each average against 1 200 €. [avgPayOk] is the requirement under the
  /// program's rule (by the accruals).
  final bool? avgPaidOk;
  final bool? avgAccruedOk;
  final bool? avgPayOk;
  final bool? headcountOk;
  final bool transition;

  /// The requirements of п. 2, 3 ч. 1 ст. 5 Закону № 1667-IX: the PDFO of 5 %
  /// (пп. 170.14¹.5 ПКУ).
  final bool? compliant;

  /// The minimum contribution of ч. 14¹ ст. 8 Закону № 2464-VI: besides
  /// [compliant], no tax debt of п. 10 ч. 2 ст. 5.
  final bool? esvMinimum;
  final String? surcharge;
  final String? esvSurcharge;
  final List<DiiaCityPersonSurcharge> persons;

  /// The accountant's mark: in that month the resident had a tax debt of over
  /// 10 minimum wages for more than 30 days (п. 10 ч. 2 ст. 5 Закону № 1667-IX,
  /// `payroll.diiaCityTaxDebt.set`), so the specialists' ESV is the ordinary
  /// one, while the PDFO of 5 % stands. [taxDebtComment] is its ground.
  final bool taxDebt;
  final String taxDebtComment;

  /// Both requirements are met (a manual record has no `compliant`).
  bool get requirementsMet =>
      compliant ?? (avgPayOk == true && headcountOk == true);

  /// A month with a requirement not met that does not matter in the
  /// transition period: only the headcount (пп. 170.14¹.6 ПКУ).
  bool get headcountOnlyInTransition =>
      transition && avgPayOk == true && headcountOk == false;
}

/// One specialist's surcharges in a month that failed the requirements.
class DiiaCityPersonSurcharge {
  const DiiaCityPersonSurcharge({
    required this.employee,
    this.employeeName,
    required this.base,
    required this.surcharge,
    required this.esvSurcharge,
  });

  factory DiiaCityPersonSurcharge.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return DiiaCityPersonSurcharge(
      employee: r.stringOr('employee', ''),
      employeeName: r.optString(r'employee$'),
      base: r.optDecimal('base') ?? '0',
      surcharge: r.optDecimal('surcharge') ?? '0',
      esvSurcharge: r.optDecimal('esvSurcharge') ?? '0',
    );
  }

  final String employee;

  /// The employee's name as the server returns it (`employee$`).
  final String? employeeName;
  final String base;
  final String surcharge;
  final String esvSurcharge;
}

/// One kind of the year's operations (`profitTax.capitalWithdrawalTax.get`).
class CapitalTaxKind {
  const CapitalTaxKind({
    required this.kind,
    required this.label,
    required this.base,
    required this.credit,
    required this.tax,
  });

  factory CapitalTaxKind.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return CapitalTaxKind(
      kind: r.stringOr('kind', ''),
      label: r.stringOr('label', ''),
      base: r.optDecimal('base') ?? '0',
      credit: r.optDecimal('credit') ?? '0',
      tax: r.optDecimal('tax') ?? '0',
    );
  }

  final String kind;
  final String label;
  final String base;
  final String credit;
  final String tax;
}

/// The tax on withdrawn capital of a year (`profitTax.capitalWithdrawalTax.get`).
class CapitalTaxSummary {
  const CapitalTaxSummary({
    required this.special,
    required this.kinds,
    required this.base,
    required this.credit,
    required this.tax,
    required this.period,
    required this.periodEnd,
    required this.filingDeadline,
    required this.paymentDeadline,
    required this.lossOfStatusEnd,
    required this.notes,
  });

  factory CapitalTaxSummary.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return CapitalTaxSummary(
      special: r.boolOr('special', false),
      kinds: [for (final k in r.mapList('kinds')) CapitalTaxKind.fromJson(k)],
      base: r.optDecimal('base') ?? '0',
      credit: r.optDecimal('credit') ?? '0',
      tax: r.optDecimal('tax') ?? '0',
      period: ClosingTaxPeriod.parse(r.optString('period')),
      periodEnd: r.optString('periodEnd'),
      filingDeadline: r.optString('filingDeadline'),
      paymentDeadline: r.optString('paymentDeadline'),
      lossOfStatusEnd: r.optString('lossOfStatusEnd'),
      notes: r.notices('notes'),
    );
  }

  /// The organization is on the special conditions in the year.
  final bool special;
  final List<CapitalTaxKind> kinds;
  final String base;
  final String credit;
  final String tax;

  /// `YEAR` or `QUARTER`. The tax reporting period; `null` for a code from a
  /// newer server.
  final ClosingTaxPeriod? period;
  final String? periodEnd;
  final String? filingDeadline;
  final String? paymentDeadline;
  final String? lossOfStatusEnd;

  /// The summary's notices, each with its catalogue code.
  final List<ServerNotice> notes;
}

/// The method that writes a status record of a resident of Дія Сіті. Its
/// verdict for the caller disables the buttons of the panel (`methodPermit`).
const diiaCityStatusSetMethod = 'org.diiaCityStatus.set';

/// The method that writes (and clears) a month's manual record of the Дія Сіті
/// conditions.
const diiaCityComplianceSetMethod = 'payroll.diiaCityCompliance.set';

/// The preliminary assessment of a month before its closing.
const diiaCityCompliancePreviewMethod = 'payroll.diiaCityCompliance.preview';

/// The method that writes (and clears) a month's tax debt mark (п. 10 ч. 2
/// ст. 5 Закону № 1667-IX).
const diiaCityTaxDebtSetMethod = 'payroll.diiaCityTaxDebt.set';

/// Typed calls of the `diiaCity.*` methods and of the summary of the tax on
/// withdrawn capital.
class DiiaCityApi {
  const DiiaCityApi(this.rpc);

  final Rpc rpc;

  Future<DiiaCityStatus> status(String org, {String? date}) async =>
      DiiaCityStatus.fromJson(
        asJsonMap(
          await rpc.call('org.diiaCityStatus.get', {'org': org, 'date': ?date}),
          'org.diiaCityStatus.get',
        ),
      );

  Future<List<DiiaCityStatus>> history(String org) async => [
    for (final r in asJsonList(
      await rpc.call('org.diiaCityStatus.list', {'org': org}),
      'org.diiaCityStatus.list',
    ))
      DiiaCityStatus.fromJson(asJsonMap(r, 'org.diiaCityStatus.list')),
  ];

  /// `org.diiaCityStatus.set`: returns the warnings of the profile rules
  /// computed on save; the record is saved regardless.
  Future<List<ServerNotice>> setStatus(
    String org,
    DiiaCityStatus record,
  ) async => JsonReader(
    asJsonMap(
      await rpc.call(diiaCityStatusSetMethod, {
        'org': org,
        ...record.toParams(),
      }),
      diiaCityStatusSetMethod,
    ),
  ).notices('warnings');

  Future<DiiaCityCompliance> compliance(String org, Period period) async =>
      DiiaCityCompliance.fromJson(
        period,
        await rpc.call('payroll.diiaCityCompliance.get', {
          'org': org,
          'period': period.toString(),
        }),
      );

  /// A preliminary assessment of a month before closing
  /// (`payroll.diiaCityCompliance.preview`): the record the closing step would
  /// write from the books as they are now.
  Future<DiiaCityCompliance> preview(String org, Period period) async =>
      DiiaCityCompliance.fromJson(
        period,
        await rpc.call(diiaCityCompliancePreviewMethod, {
          'org': org,
          'period': period.toString(),
        }),
      );

  /// The twelve months of [year], one call per month. Each response carries the
  /// start of accounting used by the closing: the months before it are «до
  /// початку обліку», as in the closing. A month not checked yet, from the
  /// start of accounting through [through], gets the preliminary assessment
  /// instead, so the financial director sees the risk while the month can still
  /// be helped.
  Future<List<DiiaCityCompliance>> complianceYear(
    String org,
    int year, {
    Period? through,
  }) async {
    final months = await Future.wait([
      for (var m = 1; m <= 12; m++) compliance(org, Period(year, m)),
    ]);
    return Future.wait([
      for (final m in months)
        if (!m.checked &&
            !m.beforeStart &&
            through != null &&
            m.period.compareTo(through) <= 0)
          preview(org, m.period)
        else
          Future.value(m),
    ]);
  }

  Future<void> setCompliance(
    String org,
    Period period, {
    required bool avgPayOk,
    required bool headcountOk,
    required String comment,
  }) => rpc.call(diiaCityComplianceSetMethod, {
    'org': org,
    'period': period.toString(),
    'avgPayOk': avgPayOk,
    'headcountOk': headcountOk,
    'comment': comment,
  });

  Future<void> clearCompliance(String org, Period period) => rpc.call(
    diiaCityComplianceSetMethod,
    {'org': org, 'period': period.toString(), 'clear': true},
  );

  /// Marks [period] as having a tax debt, with its ground.
  Future<void> setTaxDebt(
    String org,
    Period period, {
    required String comment,
  }) => rpc.call(diiaCityTaxDebtSetMethod, {
    'org': org,
    'period': period.toString(),
    'taxDebt': true,
    'comment': comment,
  });

  /// Removes the tax debt mark of [period].
  Future<void> clearTaxDebt(String org, Period period) => rpc.call(
    diiaCityTaxDebtSetMethod,
    {'org': org, 'period': period.toString(), 'clear': true},
  );

  Future<CapitalTaxSummary> capitalTax(String org, int year) async =>
      CapitalTaxSummary.fromJson(
        asJsonMap(
          await rpc.call('profitTax.capitalWithdrawalTax.get', {
            'org': org,
            'year': year,
          }),
          'profitTax.capitalWithdrawalTax.get',
        ),
      );
}

final diiaCityApiProvider = Provider<DiiaCityApi>(
  (ref) => DiiaCityApi(ref.watch(rpcProvider)),
);

/// The status record's fields: the value fields of the `diia_city_status`
/// information register in the model. The labels and regimes come from the
/// model, not from the client.
final diiaCityStatusFieldsProvider =
    FutureProvider.autoDispose<List<FieldMeta>>(
      (ref) async =>
          infoRegisterValues(await metaModelOf(ref), diiaCityStatusRegister),
    );

/// History of the status records of an organization, oldest first; it
/// follows the changes of the records.
final diiaCityHistoryProvider = FutureProvider.autoDispose
    .family<List<DiiaCityStatus>, String>((ref, org) {
      reloadOnChanges(ref, (c) => c.kind == AuditEntity.diiaCityStatus);
      return ref.watch(diiaCityApiProvider).history(org);
    });

/// The twelve months of a year's compliance register, with the months not
/// checked yet through [through] assessed preliminarily. Every change that may
/// alter the books reloads it ([ChangeNotification.mayChangeBooks]: a month
/// closing rewrites that month's record, a document or a rate moves the
/// preliminary assessment). Sorting the table (`uiPrefs`) does not run the
/// closing step again for each unclosed month.
final diiaCityComplianceProvider = FutureProvider.autoDispose
    .family<
      List<DiiaCityCompliance>,
      ({String org, int year, Period? through})
    >((ref, key) {
      reloadOnChanges(ref, (c) => c.mayChangeBooks);
      return ref
          .watch(diiaCityApiProvider)
          .complianceYear(key.org, key.year, through: key.through);
    });

/// The tax on withdrawn capital of a year; any change reloads it (an
/// operation, a closing, the status).
final capitalTaxProvider = FutureProvider.autoDispose
    .family<CapitalTaxSummary, ({String org, int year})>((ref, key) {
      reloadOnChanges(ref, (_) => true);
      return ref.watch(diiaCityApiProvider).capitalTax(key.org, key.year);
    });

/// Label of an enum value of a [field] of the model (the value itself when
/// the model does not know it).
String enumLabelOf(List<FieldMeta> fields, String field, String value) {
  for (final f in fields) {
    if (f.name != field) continue;
    for (final v in f.enumValues) {
      if (v.value == value) return v.label;
    }
  }
  return value;
}
