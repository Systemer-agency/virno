import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/format/period.dart';
import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/ui/file_saver.dart';
import '../reports/report_logic.dart';

/// Document type filled by `payroll.preview` and `payroll.calculate`.
const payrollAccrualType = 'payroll.accrual';

/// «Виплата зарплати» (mod-payroll): through the bank it has the register
/// of the salary project.
const salaryPaymentDoc = 'payroll.salary_payment';

/// Catalog of employees (mod-payroll).
const employeeCatalog = 'employee';

/// The hire order (mod-payroll, «Прийняття на роботу»).
const hireDoc = 'hr.hire';

/// `error.data.kind` of `payroll.preview` when no employee is hired: the
/// error names the employees without a hire order or a hire date.
const notHiredKind = 'NOT_HIRED';

/// Report codes of mod-payroll.
abstract final class PayrollReports {
  static const sheet = 'payroll.sheet';
  static const payslip = 'payroll.payslip';
  static const taxReport = 'payroll.tax_report';
}

/// Parameters of a period report: the ones its metadata declares, filled
/// from the session (as the generic report viewer does); `{org, from, to}`
/// when the server did not describe the report.
JsonMap periodReportParams(
  ReportMeta? meta, {
  required String org,
  required Period period,
}) {
  if (meta == null) {
    return {'org': org, 'from': period.fromIso, 'to': period.toIso};
  }
  return {
    for (final e in defaultReportParams(meta, org: org, period: period).entries)
      if (!e.key.endsWith(r'$')) e.key: e.value,
  };
}

typedef PayrollKey = ({String org, Period period});

/// Typed calls of the `payroll.*` methods.
class PayrollApi {
  const PayrollApi(this.rpc);

  final Rpc rpc;

  /// The payroll document of the month filled without saving
  /// (`payroll.preview`): the accountant checks it and saves it from the form.
  Future<Document> preview(String org, Period period) async =>
      Document.fromJson(
        asJsonMap(
          await rpc.call('payroll.preview', {
            'org': org,
            'period': period.toString(),
          }),
          'payroll.preview',
        ),
      );

  /// The salary project register file of a payment through the bank
  /// (`payroll.bankRegister.export`): CSV by the template on the bank account
  /// card, in [encoding] (`windows-1251` by default).
  Future<BankRegisterFile> exportBankRegister({
    required String doc,
    String? encoding,
  }) async => BankRegisterFile.fromJson(
    asJsonMap(
      await rpc.call('payroll.bankRegister.export', {
        'doc': doc,
        'encoding': ?encoding,
      }),
      'payroll.bankRegister.export',
    ),
  );

  Future<ReportResult> payslip(
    String org,
    Period period,
    String employee,
  ) async => ReportResult.fromJson(
    asJsonMap(
      await rpc.call('payroll.payslip.get', {
        'org': org,
        'period': period.toString(),
        'employee': employee,
      }),
      'payroll.payslip.get',
    ),
  );
}

/// A salary project's register file (`payroll.bankRegister.export`).
class BankRegisterFile {
  const BankRegisterFile({
    required this.fileName,
    required this.content,
    required this.encoding,
    required this.count,
    required this.total,
  });

  factory BankRegisterFile.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return BankRegisterFile(
      fileName: r.stringOr('fileName', 'salary_register.csv'),
      content: r.stringOr('content', ''),
      encoding: r.stringOr('encoding', ''),
      count: r.intOr('count', 0),
      total: r.optDecimal('total') ?? '0',
    );
  }

  final String fileName;

  /// The file's bytes, base64.
  final String content;
  final String encoding;

  /// The number of employees.
  final int count;

  /// The register total, a decimal string.
  final String total;
}

/// Saves the bytes of a file that the payroll provides (a salary project
/// register): a browser download or a file on the desktop client.
typedef PayrollFileSaver = Future<String> Function(
  String fileName,
  List<int> bytes, {
  String mimeType,
});

final payrollFileSaverProvider = Provider<PayrollFileSaver>(
  (ref) => saveBytesFile,
);

final payrollApiProvider = Provider<PayrollApi>(
  (ref) => PayrollApi(ref.watch(rpcProvider)),
);

/// Payroll accrual documents of the period (not marked for deletion); a
/// change of a document reloads them.
final payrollAccrualsProvider = FutureProvider.autoDispose
    .family<List<DocListItem>, PayrollKey>((ref, key) async {
      reloadOnChanges(ref, (c) => c.isDocument);
      final page = await ref
          .watch(apiProvider)
          .docList(
            org: key.org,
            types: const [payrollAccrualType],
            from: key.period.fromIso,
            to: key.period.toIso,
            limit: 50,
          );
      return [
        for (final d in page.items)
          if (!d.deletionMark) d,
      ];
    });

/// A period report together with the parameters it was formed with.
typedef FormedReport = ({JsonMap params, ReportResult result});

/// A period report of the payroll; a change of a document forms it again.
final payrollReportProvider = FutureProvider.autoDispose
    .family<FormedReport, ({String org, Period period, String code})>((
      ref,
      key,
    ) async {
      reloadOnChanges(ref, (c) => c.isDocument);
      final meta = await ref.watch(reportMetaProvider(key.code).future);
      final params = periodReportParams(meta, org: key.org, period: key.period);
      final result = await ref.watch(apiProvider).reportRun(key.code, params);
      return (params: params, result: result);
    });

/// An employee's payslip, formed again when a document changes.
final payslipProvider = FutureProvider.autoDispose
    .family<ReportResult, ({String org, Period period, String employee})>((
      ref,
      key,
    ) {
      reloadOnChanges(ref, (c) => c.isDocument);
      return ref
          .watch(payrollApiProvider)
          .payslip(key.org, key.period, key.employee);
    });

/// Employee state at a date from HR orders (`payroll.employee.list`).
class PayrollEmployee {
  const PayrollEmployee({
    required this.id,
    required this.code,
    required this.name,
    this.employed = true,
    this.hireDate,
    this.dismissalDate,
    this.salary,
    this.position = '',
  });

  factory PayrollEmployee.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return PayrollEmployee(
      id: r.requireString('id'),
      code: r.stringOr('code', ''),
      name: r.stringOr('name', ''),
      employed: r.boolOr('employed', true),
      hireDate: r.optString('hireDate'),
      dismissalDate: r.optString('dismissalDate'),
      salary: r.optDecimal('salary'),
      position: r.optString(r'position$') ?? '',
    );
  }

  final String id;
  final String code;
  final String name;

  /// Employed on the requested date.
  final bool employed;
  final String? hireDate;
  final String? dismissalDate;

  /// Salary by the latest HR order, decimal string.
  final String? salary;

  /// Position name by the latest HR order.
  final String position;

  /// Worked at least one day of [period]: hired by its end and not
  /// dismissed before its start.
  bool workedIn(Period period) {
    final hired = hireDate;
    if (hired != null && hired.compareTo(period.toIso) > 0) return false;
    final dismissed = dismissalDate;
    return dismissed == null || dismissed.compareTo(period.fromIso) >= 0;
  }
}

extension PayrollEmployeesApi on PayrollApi {
  /// Employees of [org] with their HR state on [date] (`YYYY-MM-DD`).
  Future<List<PayrollEmployee>> employees(String org, String date) async => [
    for (final j in asJsonList(
      await rpc.call('payroll.employee.list', {'org': org, 'date': date}),
      'payroll.employee.list',
    ))
      PayrollEmployee.fromJson(asJsonMap(j, 'payroll.employee.list')),
  ];
}

/// Employees who worked in the period, with their state at its end.
final employeesProvider = FutureProvider.autoDispose
    .family<List<PayrollEmployee>, PayrollKey>((ref, key) async {
      final all = await ref
          .watch(payrollApiProvider)
          .employees(key.org, key.period.toIso);
      return [
        for (final e in all)
          if (e.workedIn(key.period)) e,
      ];
    });
