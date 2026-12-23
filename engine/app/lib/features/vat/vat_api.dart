import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/notification.dart';
import '../../core/models/server_notice.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';
import 'vat_models.dart';

/// The names of the `vat.*` methods that write: a screen asks whether the
/// caller may run them (`methodPermit`) and disables its buttons with the
/// server's reason.
abstract final class VatMethods {
  /// «Сформувати ПН за період».
  static const generate = 'vat.taxInvoice.generate';

  /// «Надіслати в ЄРПН», «Надіслати всі неподані».
  static const submit = 'vat.erpn.submit';

  /// «Стан у ЄРПН (M.E.Doc)».
  static const record = 'vat.erpn.record';

  /// «Пояснення» до зупиненої ПН: реєстрація, як [submit] (`RUN` реєстру).
  static const explain = 'vat.erpn.explain';

  /// «Зареєстровано покупцем (симуляція)».
  static const registerByBuyer = 'vat.erpn.registerByBuyer';

  /// «Таблиця даних платника ПДВ»: «Записати».
  static const dataTableSet = 'vat.dataTable.set';

  /// A month's VAT return settings: «Записати».
  static const returnSettingsSet = 'vat.declarationSettings.set';
}

/// Typed calls of the `vat.*` methods.
class VatApi {
  const VatApi(this.rpc);

  final Rpc rpc;

  Future<JsonMap> _map(String method, JsonMap params) async =>
      asJsonMap(await rpc.call(method, params), method);

  Future<List<JsonMap>> _list(String method, JsonMap params) async => [
    for (final e in asJsonList(await rpc.call(method, params), method))
      asJsonMap(e, method),
  ];

  Future<List<TaxInvoiceEntry>> erpnStatus(String org, String period) async => [
    for (final j in await _list('vat.erpnStatus.list', {
      'org': org,
      'period': period,
    }))
      TaxInvoiceEntry.fromJson(j),
  ];

  Future<GenerateResult> generateTaxInvoices(String org, String period) async =>
      GenerateResult.fromJson(
        await _map(VatMethods.generate, {'org': org, 'period': period}),
      );

  /// Sends a tax invoice to the ЄРПН simulator. [date] is the submission
  /// date (`YYYY-MM-DD`); the server's business date when omitted.
  Future<ErpnSubmitResult> submit(String docId, {String? date}) async =>
      ErpnSubmitResult.fromJson(
        await _map(VatMethods.submit, {'id': docId, 'date': ?date}),
      );

  /// The state of a document in ЄРПН entered from M.E.Doc
  /// (`vat.erpn.record`): `REGISTERED` with the number, `SUSPENDED`,
  /// `REJECTED`.
  Future<ErpnSubmitResult> record(
    String docId, {
    required String date,
    VatErpnStatus status = VatErpnStatus.registered,
    String? regNumber,
    String? reason,
  }) async => ErpnSubmitResult.fromJson(
    await _map(VatMethods.record, {
      'id': docId,
      'date': date,
      'status': status.wire,
      if (regNumber != null && regNumber.isNotEmpty) 'regNumber': regNumber,
      if (reason != null && reason.isNotEmpty) 'reason': reason,
    }),
  );

  /// The tax invoices and adjustments of a month in one ZIP for M.E.Doc
  /// (`regforms.documents.export`).
  Future<MedocExportResult> exportForMedoc(
    String org,
    String period, {
    RegformsExportScope scope = RegformsExportScope.notExported,
  }) async => MedocExportResult.fromJson(
    await _map('regforms.documents.export', {
      'org': org,
      'period': period,
      'scope': scope.wire,
    }),
  );

  /// What importing suppliers' DPS XML would do, without writing anything
  /// (`vat.incomingInvoice.check`).
  Future<IncomingCheckResult> checkIncoming(
    String org,
    IncomingImportRequest request,
  ) async => IncomingCheckResult.fromJson(
    await _map('vat.incomingInvoice.check', request.toJson(org)),
  );

  /// The tax invoices and adjustments of suppliers from the XML of the DPS
  /// (`vat.incomingInvoice.import`): what it created.
  Future<IncomingImportResult> importIncoming(
    String org,
    IncomingImportRequest request,
  ) async => IncomingImportResult.fromJson(
    await _map('vat.incomingInvoice.import', request.toJson(org)),
  );

  /// The state after the explanation: `status` is `null` for a status from a
  /// newer server, with `raw` as the server sent it; `warnings` are the
  /// warnings of the call.
  Future<({VatErpnStatus? status, String raw, List<ServerNotice> warnings})>
  explain(String docId, String text, {String? date}) async {
    final r = JsonReader(
      await _map(VatMethods.explain, {
        'id': docId,
        'text': text,
        'date': ?date,
      }),
    );
    final raw = r.optString('status');
    return (
      status: erpnStatusOf(raw),
      raw: raw ?? '',
      warnings: r.notices('warnings'),
    );
  }

  /// Simulated registration of a decreasing РК by the buyer.
  Future<ErpnSubmitResult> buyerRegister(String docId, {String? date}) async =>
      ErpnSubmitResult.fromJson(
        await _map(VatMethods.registerByBuyer, {'id': docId, 'date': ?date}),
      );

  /// Receipts of a document in ЄРПН, oldest first.
  Future<List<ErpnReceipt>> history(String docId) async => [
    for (final j in await _list('vat.erpnReceipt.list', {'id': docId}))
      ErpnReceipt.fromJson(j),
  ];

  /// The totals of the registry of [period] (`vat.erpnStatusTotals.get`).
  Future<VatErpnTotals> erpnTotals(String org, String period) async =>
      VatErpnTotals.fromJson(
        await _map('vat.erpnStatusTotals.get', {'org': org, 'period': period}),
      );

  /// The deadline totals for [from]–[to] (`vat.deadlineTotals.get`).
  Future<VatErpnTotals> deadlineTotals(
    String org,
    String from,
    String to,
  ) async => VatErpnTotals.fromJson(
    await _map('vat.deadlineTotals.get', {'org': org, 'from': from, 'to': to}),
  );

  Future<List<VatDeadline>> deadlines(
    String org,
    String from,
    String to,
  ) async => [
    for (final j in await _list('vat.deadline.list', {
      'org': org,
      'from': from,
      'to': to,
    }))
      VatDeadline.fromJson(j),
  ];

  Future<VatDataTable> dataTable(String org) async =>
      VatDataTable.fromJson(await _map('vat.dataTable.get', {'org': org}));

  Future<VatDataTable> saveDataTable(String org, List<DataCode> codes) async =>
      VatDataTable.fromJson(
        await _map(VatMethods.dataTableSet, {
          'org': org,
          'codes': [for (final c in codes) c.toJson()],
        }),
      );

  Future<SeaBalance> seaBalance(String org, String date) async =>
      SeaBalance.fromJson(
        await _map('vat.registrationLimit.get', {'org': org, 'date': date}),
      );

  Future<VatDeclaration> declaration(String org, String period) async =>
      VatDeclaration.fromJson(
        await _map('vat.declaration.get', {'org': org, 'period': period}),
      );

  /// `vat.correctionPlan.get`: a clarifying calculation, a «звітна нова» return
  /// or nothing, as of the server's business date.
  Future<VatCorrectionPlan> correctionPlan(String org, String period) async =>
      VatCorrectionPlan.fromJson(
        await _map('vat.correctionPlan.get', {'org': org, 'period': period}),
      );

  Future<VatReturnSettings> returnSettings(String org, String period) async =>
      VatReturnSettings.fromJson(
        await _map('vat.declarationSettings.get', {
          'org': org,
          'period': period,
        }),
      );

  /// `vat.declarationSettings.set`; field errors (1001) come with paths like
  /// `refundPayments[0].tax`.
  Future<VatReturnSettings> saveReturnSettings(
    String org,
    String period,
    VatReturnSettings settings,
  ) async => VatReturnSettings.fromJson(
    await _map(VatMethods.returnSettingsSet, {
      'org': org,
      'period': period,
      ...settings.toJson(),
    }),
  );
}

final vatApiProvider = Provider<VatApi>(
  (ref) => VatApi(ref.watch(rpcProvider)),
);

/// Organization + month key of the VAT views.
typedef VatPeriodKey = ({String org, String period});

/// Documents (tax invoices, their posting, receipts, payments) change the
/// views of the VAT page: each of them reloads on a change of a document.
bool _documentChanged(ChangeNotification c) => c.isDocument;

final erpnRegistryProvider = FutureProvider.autoDispose
    .family<List<TaxInvoiceEntry>, VatPeriodKey>((ref, key) {
      reloadOnChanges(ref, _documentChanged);
      return ref.watch(vatApiProvider).erpnStatus(key.org, key.period);
    });

final erpnTotalsProvider = FutureProvider.autoDispose
    .family<VatErpnTotals, VatPeriodKey>((ref, key) {
      reloadOnChanges(ref, _documentChanged);
      return ref.watch(vatApiProvider).erpnTotals(key.org, key.period);
    });

final vatDeadlineTotalsProvider = FutureProvider.autoDispose
    .family<VatErpnTotals, ({String org, String from, String to})>((ref, key) {
      reloadOnChanges(ref, _documentChanged);
      return ref
          .watch(vatApiProvider)
          .deadlineTotals(key.org, key.from, key.to);
    });

final vatDeadlinesProvider = FutureProvider.autoDispose
    .family<List<VatDeadline>, ({String org, String from, String to})>((
      ref,
      key,
    ) {
      reloadOnChanges(ref, _documentChanged);
      return ref.watch(vatApiProvider).deadlines(key.org, key.from, key.to);
    });

final vatDataTableProvider = FutureProvider.autoDispose
    .family<VatDataTable, String>(
      (ref, org) => ref.watch(vatApiProvider).dataTable(org),
    );

final seaBalanceProvider = FutureProvider.autoDispose
    .family<SeaBalance, ({String org, String date})>((ref, key) {
      reloadOnChanges(ref, _documentChanged);
      return ref.watch(vatApiProvider).seaBalance(key.org, key.date);
    });

final vatDeclarationProvider = FutureProvider.autoDispose
    .family<VatDeclaration, VatPeriodKey>((ref, key) {
      reloadOnChanges(ref, _documentChanged);
      return ref.watch(vatApiProvider).declaration(key.org, key.period);
    });

final vatCorrectionPlanProvider = FutureProvider.autoDispose
    .family<VatCorrectionPlan, VatPeriodKey>((ref, key) {
      reloadOnChanges(ref, _documentChanged);
      return ref.watch(vatApiProvider).correctionPlan(key.org, key.period);
    });

/// Business date of the server (`system.info.today`), falling back to the
/// device clock while it is unknown.
final businessTodayProvider = Provider<DateTime>((ref) {
  final today = ref.watch(systemInfoProvider).value?.today;
  final parsed = today == null ? null : DateTime.tryParse(today);
  return parsed ?? DateTime.now();
});
