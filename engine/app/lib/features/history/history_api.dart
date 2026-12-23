import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import 'history_models.dart';

export 'history_models.dart';

/// Versions, diffs, restoring and the change journal.
class HistoryApi {
  const HistoryApi(this.rpc);

  final Rpc rpc;

  Future<JsonMap> _map(String method, JsonMap params) async =>
      asJsonMap(await rpc.call(method, params), method);

  Future<List<JsonMap>> _list(String method, JsonMap params) async => [
    for (final v in asJsonList(await rpc.call(method, params), method))
      if (v is Map) asJsonMap(v),
  ];

  // --- documents -----------------------------------------------------------

  Future<List<DocVersion>> docVersions(String id) async => [
    for (final j in await _list('doc.version.list', {'id': id}))
      DocVersion.fromJson(j),
  ];

  Future<Document> docVersion(String id, int version) async =>
      Document.fromJson(
        await _map('doc.version.get', {'id': id, 'version': version}),
      );

  /// `doc.version.diff {id, from, to? | doc?}`: from version [from] to version [to]
  /// (the current one by default) or to the unsaved form [doc].
  Future<DocDiff> docDiff(
    String id, {
    required int from,
    int? to,
    JsonMap? doc,
  }) async => DiffResult.fromJson(
    await _map('doc.version.diff', {
      'id': id,
      'from': from,
      'to': ?to,
      'doc': ?doc,
    }),
  );

  Future<Document> docRestoreVersion(
    String id, {
    required int version,
    required int expectedVersion,
  }) async => Document.fromJson(
    await _map('doc.version.restore', {
      'id': id,
      'version': version,
      'expectedVersion': expectedVersion,
    }),
  );

  // --- catalogs ------------------------------------------------------------

  Future<List<CatalogVersion>> catalogVersions(String id) async => [
    for (final j in await _list('catalog.version.list', {'id': id}))
      HistoryVersion.fromJson(j),
  ];

  Future<CatalogItem> catalogVersion(String id, int version) async =>
      CatalogItem.fromJson(
        await _map('catalog.version.get', {'id': id, 'version': version}),
      );

  Future<CatalogDiff> catalogDiff(
    String id, {
    required int from,
    int? to,
    JsonMap? item,
  }) async => DiffResult.fromJson(
    await _map('catalog.version.diff', {
      'id': id,
      'from': from,
      'to': ?to,
      'item': ?item,
    }),
  );

  Future<CatalogItem> catalogRestoreVersion(
    String id, {
    required int version,
    required int expectedVersion,
  }) async => CatalogItem.fromJson(
    await _map('catalog.version.restore', {
      'id': id,
      'version': version,
      'expectedVersion': expectedVersion,
    }),
  );

  // --- the journal ---------------------------------------------------------

  Future<AuditPage> auditList(AuditQuery q) async =>
      AuditPage.fromJson(await _map('audit.operation.list', q.toJson()));

  Future<AuditOp> auditGet(int id) async =>
      AuditOp.fromJson(await _map('audit.operation.get', {'id': id}));

  Future<AuditPage> auditEntityHistory(
    String entity,
    String entityId, {
    int? cursor,
  }) async => AuditPage.fromJson(
    await _map('audit.entry.list', {
      'entity': entity,
      'entityId': entityId,
      'cursor': ?cursor,
    }),
    entries: true,
  );

  Future<AuditVerify> auditVerify({int? fromId}) async => AuditVerify.fromJson(
    await _map('audit.chain.check', {'fromId': ?fromId}),
  );

  Future<AuditStats> auditStats() async =>
      AuditStats.fromJson(await _map('audit.stats.get', const {}));

  Future<AuditKinds> auditKinds() async =>
      AuditKinds.fromJson(await _map('audit.kind.list', const {}));
}

final historyApiProvider = Provider<HistoryApi>(
  (ref) => HistoryApi(ref.watch(rpcProvider)),
);
