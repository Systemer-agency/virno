import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';
import 'statements_models.dart';
import '../../core/session_epoch.dart';

/// The methods of `statements.*` that write: a tab asks for their verdict for
/// the caller (`methodPermit`) and disables its buttons with the server's
/// reason.
abstract final class StatementsMethods {
  static const setStatus = 'statements.approval.setStatus';
  static const comparativesSet = 'statements.comparatives.set';
  static const comparativesImport = 'statements.comparatives.import';
  static const roundingSet = 'statements.roundingAdjustment.set';
  static const categorySet = 'statements.category.set';
}

/// Methods of the financial statements (mod-closing `statements.*`).
class StatementsApi {
  const StatementsApi(this.rpc);

  final Rpc rpc;

  Future<JsonMap> _map(String method, JsonMap params) async =>
      asJsonMap(await rpc.call(method, params), method);

  /// The set of statements for the period ending [to]: forms, controls,
  /// what blocks the approval, the snapshot.
  Future<StatementsPackage> package(String org, String to) async =>
      StatementsPackage.fromJson(
        await _map('statements.package.get', {'org': org, 'to': to}),
        to: to,
      );

  /// Approves the statements of the period (a later approval supersedes
  /// the earlier one; [reason] explains a repeated approval).
  Future<void> approve(String org, String to, {String? reason}) =>
      rpc.call('statements.approve', {
        'org': org,
        'to': to,
        if (reason != null && reason.trim().isNotEmpty) 'reason': reason.trim(),
      });

  Future<List<StatementRun>> runs(String org, int year) async => [
    for (final r in JsonReader(
      await _map('statements.approval.list', {'org': org, 'year': year}),
    ).mapList('runs'))
      StatementRun.fromJson(r),
  ];

  /// `filed` after the XML was submitted, or back to `approved`.
  Future<void> setRunStatus(String id, StatementsApprovalStatus status) =>
      rpc.call(StatementsMethods.setStatus, {'id': id, 'status': status.wire});

  Future<List<Comparative>> comparatives(String org, int year) async => [
    for (final c in asJsonList(
      await rpc.call('statements.comparatives.get', {'org': org, 'year': year}),
    ))
      if (c is Map) Comparative.fromJson(asJsonMap(c)),
  ];

  /// Sets the hand-typed comparatives of [form]; empty [lines] removes them.
  /// Returns what the server keeps of [form] for the year after the save: the
  /// page shows that, not what it had before.
  Future<List<Comparative>> setComparatives({
    required String org,
    required StatementForm form,
    required int year,
    required int month,
    required List<JsonMap> lines,
  }) async => [
    for (final c in asJsonList(
      await rpc.call(StatementsMethods.comparativesSet, {
        'org': org,
        'form': form.form,
        'year': year,
        if (!form.isBalance) 'month': month,
        'column': form.comparativeColumn,
        if (form.edition.isNotEmpty) 'edition': form.edition,
        'lines': lines,
      }),
    ))
      if (c is Map) Comparative.fromJson(asJsonMap(c)),
  ];

  /// Imports the XML of the statements filed for the previous year by
  /// another program (J0901107, J0901205, J0900108, J0900207, J0900904).
  Future<JsonMap> importComparatives(String org, String base64) => _map(
    StatementsMethods.comparativesImport,
    {'org': org, 'base64': base64},
  );

  /// A manual ±1 rounding correction of a line, with its reason; `delta: 0`
  /// removes it.
  Future<void> setRoundingAdjustment({
    required String org,
    required String form,
    required String to,
    required String column,
    required String line,
    required int delta,
    String reason = '',
  }) => rpc.call(StatementsMethods.roundingSet, {
    'org': org,
    'form': form,
    'to': to,
    'column': column,
    'line': line,
    'delta': delta,
    if (reason.trim().isNotEmpty) 'reason': reason.trim(),
  });

  /// The enterprise category for [year] by the indicators of the previous year;
  /// entered values win over the ledger.
  Future<JsonMap> category(
    String org,
    int year, {
    String? assets,
    String? revenue,
    int? employees,
  }) => _map('statements.category.get', {
    'org': org,
    'year': year,
    'assets': ?assets,
    'revenue': ?revenue,
    'employees': ?employees,
  });

  Future<JsonMap> setCategory(
    String org,
    int year, {
    String? category,
    String? reason,
    String? assets,
    String? revenue,
    int? employees,
  }) => _map(StatementsMethods.categorySet, {
    'org': org,
    'year': year,
    'category': ?category,
    if (reason != null && reason.trim().isNotEmpty) 'reason': reason.trim(),
    'assets': ?assets,
    'revenue': ?revenue,
    'employees': ?employees,
  });
}

final statementsApiProvider = Provider<StatementsApi>(
  (ref) => StatementsApi(ref.watch(rpcProvider)),
);

typedef StatementsKey = ({String org, String to});

final statementsPackageProvider = FutureProvider.autoDispose
    .family<StatementsPackage, StatementsKey>((ref, key) {
      keepForSession(ref);
      // Documents, closing and the statements' own changes refresh the set.
      reloadOnChanges(ref, (_) => true);
      return ref.watch(statementsApiProvider).package(key.org, key.to);
    });

typedef StatementsYearKey = ({String org, int year});

final statementRunsProvider = FutureProvider.autoDispose
    .family<List<StatementRun>, StatementsYearKey>((ref, key) {
      keepForSession(ref);
      return ref.watch(statementsApiProvider).runs(key.org, key.year);
    });

final comparativesProvider = FutureProvider.autoDispose
    .family<List<Comparative>, StatementsYearKey>((ref, key) {
      keepForSession(ref);
      return ref.watch(statementsApiProvider).comparatives(key.org, key.year);
    });
