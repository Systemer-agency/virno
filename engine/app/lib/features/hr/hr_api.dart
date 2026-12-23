import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/api/ledger_api.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';

/// Codes of the HR catalogs, documents, reports and print forms the HR
/// screens use.
abstract final class HrCodes {
  static const employee = 'employee';
  static const person = 'person';
  static const division = 'division';
  static const position = 'position';

  static const hire = 'hr.hire';
  static const vacation = 'hr.vacation';
  static const staffSchedule = 'hr.staff_schedule';
  static const timeSheet = 'hr.time_sheet';
  static const vacationSchedule = 'hr.vacation_schedule';

  /// Print of П-2 through the report.
  static const personalCardReport = 'hr.personal_card';
  static const personalCardForm = 'hr.personal_card';
  static const timesheetForm = 'hr.timesheet';
  static const vacationNoticesForm = 'hr.vacation_notices';
}

/// Decimal string → number for comparisons (`"0.5"` → 0.5); `0` when
/// empty or malformed.
double hrNum(String? value) =>
    double.tryParse((value ?? '').replaceAll(',', '.')) ?? 0;

/// Hours without trailing zeros and with a comma: `"7.50"` → `7,5`.
String hoursLabel(String? value) {
  final v = hrNum(value);
  final text = v == v.roundToDouble()
      ? v.toInt().toString()
      : v.toStringAsFixed(2).replaceFirst(RegExp(r'0+$'), '');
  return text.replaceAll('.', ',');
}

// --- hr.staffing.get ------------------------------------------------------------

/// `hr.staffing.get`: the staffing table in force on a date and who occupies
/// it.
class Vacancies {
  const Vacancies({
    required this.schedule,
    required this.rows,
    required this.totals,
  });

  factory Vacancies.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final s = r.optMap('schedule');
    return Vacancies(
      schedule: s == null ? null : StaffScheduleRef.fromJson(s),
      rows: [for (final j in r.mapList('rows')) VacancyRow.fromJson(j)],
      totals: VacancyTotals.fromJson(r.mapOr('totals')),
    );
  }

  /// `null` if there is no staffing table on the date.
  final StaffScheduleRef? schedule;
  final List<VacancyRow> rows;
  final VacancyTotals totals;
}

class StaffScheduleRef {
  const StaffScheduleRef({
    required this.doc,
    required this.number,
    this.effectiveDate,
  });

  factory StaffScheduleRef.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return StaffScheduleRef(
      doc: r.requireString('doc'),
      number: r.stringOr('number', ''),
      effectiveDate: r.optString('effectiveDate'),
    );
  }

  final String doc;
  final String number;
  final String? effectiveDate;
}

class VacancyTotals {
  const VacancyTotals({
    this.units = '0',
    this.occupied = '0',
    this.temporarilyAbsent = '0',
    this.vacant = '0',
    this.monthlyFund = '0',
  });

  factory VacancyTotals.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VacancyTotals(
      units: r.optDecimal('units') ?? '0',
      occupied: r.optDecimal('occupied') ?? '0',
      temporarilyAbsent: r.optDecimal('temporarilyAbsent') ?? '0',
      vacant: r.optDecimal('vacant') ?? '0',
      monthlyFund: r.optDecimal('monthlyFund') ?? '0',
    );
  }

  final String units;
  final String occupied;
  final String temporarilyAbsent;
  final String vacant;
  final String monthlyFund;
}

/// One position of a division in the staffing table.
class VacancyRow {
  const VacancyRow({
    this.division,
    this.divisionName,
    required this.position,
    this.positionName,
    this.classifierCode,
    this.units = '0',
    this.salary,
    this.monthlyFund,
    this.occupied = '0',
    this.temporarilyAbsent = '0',
    this.vacant = '0',
    this.outside = false,
    this.employees = const [],
  });

  factory VacancyRow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VacancyRow(
      division: r.optString('division'),
      divisionName: r.optString(r'division$'),
      position: r.requireString('position'),
      positionName: r.optString(r'position$'),
      classifierCode: r.optString('classifierCode'),
      units: r.optDecimal('units') ?? '0',
      salary: r.optDecimal('salary'),
      monthlyFund: r.optDecimal('monthlyFund'),
      occupied: r.optDecimal('occupied') ?? '0',
      temporarilyAbsent: r.optDecimal('temporarilyAbsent') ?? '0',
      vacant: r.optDecimal('vacant') ?? '0',
      outside: r.boolOr('outside', false),
      employees: [
        for (final j in r.mapList('employees')) VacancyEmployee.fromJson(j),
      ],
    );
  }

  final String? division;

  /// The division's name as the server returns it (`division$`).
  final String? divisionName;
  final String position;

  /// The name of the position (`position$`).
  final String? positionName;
  final String? classifierCode;
  final String units;
  final String? salary;
  final String? monthlyFund;
  final String occupied;
  final String temporarilyAbsent;
  final String vacant;

  /// Occupied outside the staffing table.
  final bool outside;
  final List<VacancyEmployee> employees;

  double get vacantUnits => hrNum(vacant);

  /// Free units a hire can take: the vacancy, at most one rate.
  String? get hireRate {
    final v = vacantUnits;
    if (outside || v <= 0) return null;
    return v >= 1 ? '1' : vacant;
  }
}

class VacancyEmployee {
  const VacancyEmployee({
    required this.employee,
    required this.name,
    this.tabNumber = '',
    this.rate,
    this.salary,
    this.employment,
    this.since,
    this.absent = false,
    this.replaced = false,
  });

  factory VacancyEmployee.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VacancyEmployee(
      employee: r.requireString('employee'),
      name: r.stringOr('name', ''),
      tabNumber: r.stringOr('tabNumber', ''),
      rate: r.optDecimal('rate'),
      salary: r.optDecimal('salary'),
      employment: EmploymentType.parse(r.optString('employment')),
      since: r.optString('since'),
      absent: r.boolOr('absent', false),
      replaced: r.boolOr('replaced', false),
    );
  }

  final String employee;
  final String name;
  final String tabNumber;
  final String? rate;
  final String? salary;

  /// `null` for a kind of employment this client does not know.
  final EmploymentType? employment;
  final String? since;

  /// Temporarily absent (long absence on the date).
  final bool absent;

  /// Someone was hired to replace them.
  final bool replaced;
}

// --- hr.personalCard.get, hr.vacationRights.get, hr.tenure.get, hr.event.list ---------------

class VacationKindBalance {
  const VacationKindBalance({
    required this.kind,
    this.kindLabel = '',
    this.entitled,
    this.accrued,
    this.opening,
    this.used,
    this.compensated,
    this.balance,
    this.deferredMartial,
    this.advance,
  });

  factory VacationKindBalance.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VacationKindBalance(
      kind: r.stringOr('kind', ''),
      kindLabel: r.stringOr('kindLabel', r.stringOr('kind', '')),
      entitled: r.optDecimal('entitled'),
      accrued: r.optDecimal('accrued'),
      opening: r.optDecimal('opening'),
      used: r.optDecimal('used'),
      compensated: r.optDecimal('compensated'),
      balance: r.optDecimal('balance'),
      deferredMartial: r.optDecimal('deferredMartial'),
      advance: r.optDecimal('advance'),
    );
  }

  final String kind;
  final String kindLabel;
  final String? entitled;
  final String? accrued;
  final String? opening;
  final String? used;
  final String? compensated;
  final String? balance;
  final String? deferredMartial;
  final String? advance;
}

class WorkYear {
  const WorkYear({
    required this.from,
    required this.to,
    this.excluded = 0,
    this.counted = 0,
    this.kinds = const [],
  });

  factory WorkYear.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return WorkYear(
      from: r.requireString('from'),
      to: r.requireString('to'),
      excluded: r.intOr('excluded', 0),
      counted: r.intOr('counted', 0),
      kinds: [
        for (final j in r.mapList('kinds')) VacationKindBalance.fromJson(j),
      ],
    );
  }

  final String from;
  final String to;

  /// Days not counted into the working year (unpaid leave).
  final int excluded;
  final int counted;
  final List<VacationKindBalance> kinds;
}

/// `hr.vacationRights.get`.
class VacationRights {
  const VacationRights({this.workYears = const [], this.totals = const []});

  factory VacationRights.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return VacationRights(
      workYears: [for (final j in r.mapList('workYears')) WorkYear.fromJson(j)],
      totals: [
        for (final j in r.mapList('totals')) VacationKindBalance.fromJson(j),
      ],
    );
  }

  final List<WorkYear> workYears;
  final List<VacationKindBalance> totals;
}

/// Years, months and days of a tenure.
class TenureSpan {
  const TenureSpan({this.years = 0, this.months = 0, this.days = 0});

  factory TenureSpan.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return TenureSpan(
      years: r.intOr('years', 0),
      months: r.intOr('months', 0),
      days: r.intOr('days', 0),
    );
  }

  final int years;
  final int months;
  final int days;

  /// «5 р. 3 міс. 12 дн.».
  String get label => '$years р. $months міс. $days дн.';
}

class TenurePeriod {
  const TenurePeriod({
    required this.from,
    this.to,
    this.source = '',
    this.employer = '',
  });

  factory TenurePeriod.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return TenurePeriod(
      from: r.requireString('from'),
      to: r.optString('to'),
      source: r.stringOr('source', ''),
      employer: r.stringOr('employer', ''),
    );
  }

  final String from;
  final String? to;

  /// `card` (the table in the person's card) / `employment` (this database).
  final String source;
  final String employer;
}

/// `hr.tenure.get`.
class Tenure {
  const Tenure({
    this.insurance = const TenureSpan(),
    this.general = const TenureSpan(),
    this.ours = const TenureSpan(),
    this.sickPercent,
    this.periods = const [],
  });

  factory Tenure.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return Tenure(
      insurance: TenureSpan.fromJson(r.mapOr('insurance')),
      general: TenureSpan.fromJson(r.mapOr('general')),
      ours: TenureSpan.fromJson(r.mapOr('ours')),
      sickPercent: r.optDecimal('sickPercent'),
      periods: [for (final j in r.mapList('periods')) TenurePeriod.fromJson(j)],
    );
  }

  final TenureSpan insurance;
  final TenureSpan general;
  final TenureSpan ours;
  final String? sickPercent;
  final List<TenurePeriod> periods;
}

/// A field change made by an HR order: «Оклад: 12 000,00 → 14 000,00».
class HrChange {
  const HrChange({required this.label, this.before, this.after});

  factory HrChange.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return HrChange(
      label: r.stringOr('label', r.stringOr('field', '')),
      before: r.optString('before'),
      after: r.optString('after'),
    );
  }

  final String label;
  final String? before;
  final String? after;
}

/// A row of `hr.event.list` (also the history of `hr.personalCard.get`).
class HrEvent {
  const HrEvent({
    required this.doc,
    required this.docType,
    this.number = '',
    this.date,
    this.effectiveDate,
    this.employee,
    this.employeeName = '',
    this.event,
    this.eventName = '',
    this.summary = '',
    this.changes = const [],
  });

  factory HrEvent.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return HrEvent(
      doc: r.requireString('doc'),
      docType: r.stringOr('docType', ''),
      number: r.stringOr('number', ''),
      date: r.optString('date'),
      effectiveDate: r.optString('effectiveDate'),
      employee: r.optString('employee'),
      employeeName: r.stringOr(r'employee$', ''),
      event: HrEventKind.parse(r.optString('event')),
      eventName: r.stringOr(r'event$', ''),
      summary: r.stringOr('summary', ''),
      changes: [for (final j in r.mapList('changes')) HrChange.fromJson(j)],
    );
  }

  final String doc;
  final String docType;
  final String number;
  final String? date;
  final String? effectiveDate;
  final String? employee;
  final String employeeName;

  /// The event kind (`HrEventKind`); `null` if there is none or it is a kind
  /// from a newer server.
  final HrEventKind? event;

  /// The server's name of the event (`event$`): «Прийняття», «Переведення» …
  final String eventName;
  final String summary;
  final List<HrChange> changes;

  /// The event name for the «Подія» column: the server's (`event$`), or the
  /// label of its kind.
  String get eventLabel =>
      eventName.isNotEmpty ? eventName : (event?.label ?? '');
}

class HrAbsence {
  const HrAbsence({
    required this.doc,
    this.number = '',
    this.kind = '',
    required this.from,
    required this.to,
  });

  factory HrAbsence.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return HrAbsence(
      doc: r.requireString('doc'),
      number: r.stringOr('number', ''),
      kind: r.stringOr('kind', ''),
      from: r.requireString('from'),
      to: r.stringOr('to', r.requireString('from')),
    );
  }

  final String doc;
  final String number;

  /// «відпустка», «лікарняний».
  final String kind;
  final String from;
  final String to;
}

class HrDeadline {
  const HrDeadline({required this.kind, this.date, this.label = ''});

  factory HrDeadline.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return HrDeadline(
      kind: r.stringOr('kind', ''),
      date: r.optString('date'),
      label: r.stringOr('label', ''),
    );
  }

  /// `contract` / `probation`.
  final String kind;
  final String? date;
  final String label;
}

/// `hr.personalCard.get`: the personal file of an employee on a date.
class PersonalCard {
  const PersonalCard({
    required this.employee,
    required this.person,
    this.terms,
    this.history = const [],
    this.vacations = const VacationRights(),
    this.absences = const [],
    this.military,
    required this.tenure,
    this.deadlines = const [],
  });

  factory PersonalCard.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final vac = r.optMap('vacations');
    return PersonalCard(
      employee: r.mapOr('employee'),
      person: asJsonMap(json['person'], 'person'),
      terms: r.optMap('terms'),
      history: [for (final j in r.mapList('history')) HrEvent.fromJson(j)],
      vacations: vac == null
          ? const VacationRights()
          : VacationRights.fromJson(vac),
      absences: [for (final j in r.mapList('absences')) HrAbsence.fromJson(j)],
      military: r.optMap('military'),
      tenure: Tenure.fromJson(asJsonMap(json['tenure'], 'tenure')),
      deadlines: [
        for (final j in r.mapList('deadlines')) HrDeadline.fromJson(j),
      ],
    );
  }

  /// `{id, name, tabNumber, rnokpp, employment, employment$, hireDate,
  /// dismissalDate, contractKind, contractKind$, contractEnd, probationEnd,
  /// person}`.
  final JsonMap employee;

  /// The person card with its HR extension and `name` (every employee has
  /// one).
  final JsonMap person;

  /// Terms on the date: division, position, salary, rate, schedule.
  final JsonMap? terms;
  final List<HrEvent> history;
  final VacationRights vacations;
  final List<HrAbsence> absences;

  /// The row of `person.data.military` on the date.
  final JsonMap? military;
  final Tenure tenure;
  final List<HrDeadline> deadlines;

  String get name => JsonReader(employee).stringOr('name', '');
  String get personId => JsonReader(employee).requireString('person');

  /// Rows of the person's military records, newest first.
  List<JsonMap> get militaryRows {
    final rows = JsonReader(person).mapList('military');
    return [...rows]..sort(
      (a, b) =>
          (b['from']?.toString() ?? '').compareTo(a['from']?.toString() ?? ''),
    );
  }
}

/// An employee of the organization with the HR state on a date
/// (`payroll.employee.list`).
class HrEmployee {
  const HrEmployee({
    required this.id,
    required this.code,
    required this.name,
    this.employed = true,
    this.position = '',
    this.hireDate,
    this.dismissalDate,
  });

  factory HrEmployee.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return HrEmployee(
      id: r.requireString('id'),
      code: r.stringOr('code', ''),
      name: r.stringOr('name', ''),
      employed: r.boolOr('employed', true),
      position: r.stringOr(r'position$', ''),
      hireDate: r.optString('hireDate'),
      dismissalDate: r.optString('dismissalDate'),
    );
  }

  final String id;
  final String code;
  final String name;
  final bool employed;
  final String position;
  final String? hireDate;
  final String? dismissalDate;
}

// --- the API -----------------------------------------------------------------

/// Typed calls of the `hr.*` methods.
class HrApi {
  const HrApi(this.rpc);

  final Rpc rpc;

  Future<JsonMap> _map(String method, JsonMap params) async =>
      asJsonMap(await rpc.call(method, params), method);

  Future<Vacancies> vacancies({
    required String org,
    required String date,
    String? division,
  }) async => Vacancies.fromJson(
    await _map('hr.staffing.get', {
      'org': org,
      'date': date,
      'division': ?division,
    }),
  );

  Future<PersonalCard> personalCard({
    required String org,
    required String employee,
    required String date,
  }) async => PersonalCard.fromJson(
    await _map('hr.personalCard.get', {
      'org': org,
      'employee': employee,
      'date': date,
    }),
  );

  Future<Tenure> tenure({
    required String person,
    required String date,
    String? org,
  }) async => Tenure.fromJson(
    await _map('hr.tenure.get', {'person': person, 'date': date, 'org': ?org}),
  );

  Future<List<HrEvent>> events({
    required String org,
    required String from,
    required String to,
    String? employee,
    List<String>? kinds,
  }) async => [
    for (final j in asJsonList(
      await rpc.call('hr.event.list', {
        'org': org,
        'from': from,
        'to': to,
        'employee': ?employee,
        if (kinds != null && kinds.isNotEmpty) 'kinds': kinds,
      }),
      'hr.event.list',
    ))
      HrEvent.fromJson(asJsonMap(j, 'hr.event.list')),
  ];

  /// Employees of [org] with their state on [date].
  Future<List<HrEmployee>> employees(String org, String date) async => [
    for (final j in asJsonList(
      await rpc.call('payroll.employee.list', {'org': org, 'date': date}),
      'payroll.employee.list',
    ))
      HrEmployee.fromJson(asJsonMap(j, 'payroll.employee.list')),
  ];
}

final hrApiProvider = Provider<HrApi>((ref) => HrApi(ref.watch(rpcProvider)));

/// A catalog type's tables (`tables` of the model's catalog types): the
/// person's military records, tenure and other tables of the HR extension. The
/// client's generic card shows only the fields, so the HR screens edit these
/// tables themselves.
final hrCatalogTablesProvider = FutureProvider.autoDispose
    .family<List<TableMeta>, String>(
      (ref, type) async =>
          (await ref.watch(catalogTypeProvider(type).future))?.tables ??
          const [],
    );

/// Saves [rows] as the table [table] of the catalog item [id] of [type]
/// (the other data stay as they are on the server). Field errors come back
/// as 1001 with paths `data.<table>[i].<field>`.
Future<CatalogItem> saveCatalogTable(
  LedgerApi api, {
  required String type,
  required String id,
  required String table,
  required List<JsonMap> rows,
}) async {
  final item = await api.catalogGet(type, id);
  // Drops display texts (`tck$`): they are for the screen, not for the
  // database.
  final clean = [
    for (final r in rows)
      {
        for (final e in r.entries)
          if (!e.key.endsWith(r'$')) e.key: e.value,
      },
  ];
  final data = deepCopyMap(item.data)..[table] = clean;
  return api.catalogSave(type, item.copyWith(data: data));
}
