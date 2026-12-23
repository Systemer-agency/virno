import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/report_variant.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';

/// Saved report variants (the engine's `report.variant.*`) for every report:
/// parameter variants of the ready reports (`PARAMS`) and the specs of a report
/// that brings its own variant spec (`BUILDER`, the report builder).
class VariantsApi {
  const VariantsApi(this.rpc);

  final Rpc rpc;

  Future<JsonMap> _map(String method, [JsonMap? params]) async =>
      asJsonMap(await rpc.call(method, params), method);

  Future<List<JsonMap>> _list(String method, [JsonMap? params]) async => [
    for (final e in asJsonList(await rpc.call(method, params), method))
      asJsonMap(e, method),
  ];

  Future<List<VariantInfo>> list({
    String? report,
    ReportVariantKind? kind,
    String? search,
    bool includeDeleted = false,
  }) async => [
    for (final j in await _list('report.variant.list', {
      'report': ?report,
      'kind': ?kind?.wire,
      if (search != null && search.isNotEmpty) 'search': search,
      if (includeDeleted) 'includeDeleted': true,
    }))
      VariantInfo.fromJson(j),
  ];

  Future<VariantFull> get(String id) async =>
      VariantFull.fromJson(await _map('report.variant.get', {'id': id}));

  Future<VariantFull> save(VariantDraft d) async =>
      VariantFull.fromJson(await _map('report.variant.save', d.toJson()));

  Future<VariantInfo> markDeleted(
    String id, {
    required bool mark,
    required int version,
  }) async => VariantInfo.fromJson(
    await _map('report.variant.markDeleted', {
      'id': id,
      'mark': mark,
      'version': version,
    }),
  );

  /// Makes [variant] the default of [report] for the current user;
  /// `null` resets it.
  Future<void> setDefault(String report, String? variant) async {
    await rpc.call('report.variant.setDefault', {
      'report': report,
      'variant': ?variant,
    });
  }

  Future<List<VariantVersion>> history(String id) async => [
    for (final j in await _list('report.variant.listVersions', {'id': id}))
      VariantVersion.fromJson(j),
  ];

  Future<List<VariantImportResult>> import(List<LocalVariant> items) async => [
    for (final j in await _list('report.variant.import', {
      'items': [for (final v in items) v.toJson()],
    }))
      (
        name: JsonReader(j).stringOr('name', ''),
        id: JsonReader(j).stringOr('id', ''),
        renamedTo: JsonReader(j).optString('renamedTo'),
      ),
  ];
}

final variantsApiProvider = Provider<VariantsApi>(
  (ref) => VariantsApi(ref.watch(rpcProvider)),
);

/// A saved variant with its form (`report.variant.get`).
final variantProvider = FutureProvider.autoDispose.family<VariantFull, String>(
  (ref, id) => ref.watch(variantsApiProvider).get(id),
);
