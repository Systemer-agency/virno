import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';
import 'z_report_file.dart';

/// Codes of mod-retail used by the client.
abstract final class RetailCodes {
  static const store = 'retail.store';
  static const salesReport = 'retail.sales_report';
  static const zJournal = 'retail.z_journal';
  static const importMethod = 'retail.zReport.import';
}

/// A «Звіт про роздрібні продажі» created by the import.
class ImportedZReport {
  const ImportedZReport({
    required this.id,
    required this.number,
    required this.date,
    required this.prroFiscalNumber,
    required this.zFiscalNumber,
    required this.posted,
    this.problems = const [],
  });

  factory ImportedZReport.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ImportedZReport(
      id: r.requireString('id'),
      number: r.stringOr('number', ''),
      date: r.stringOr('date', ''),
      prroFiscalNumber: r.stringOr('prroFiscalNumber', ''),
      zFiscalNumber: r.stringOr('zFiscalNumber', ''),
      posted: DocStatus.parse(r.optString('status')) == DocStatus.posted,
      problems: r.notices('problems'),
    );
  }

  final String id;
  final String number;
  final String date;
  final String prroFiscalNumber;
  final String zFiscalNumber;

  /// `false` if saved as a «на розгляд» draft (see [problems]).
  final bool posted;

  /// Why it stayed a draft: notices of the catalogue (`problems`).
  final List<ServerNotice> problems;

  /// A copy for a document that was posted or unposted since the import; a
  /// posted one has no reasons to stay a draft.
  ImportedZReport withPosted(bool posted) => ImportedZReport(
    id: id,
    number: number,
    date: date,
    prroFiscalNumber: prroFiscalNumber,
    zFiscalNumber: zFiscalNumber,
    posted: posted,
    problems: posted ? const [] : problems,
  );
}

/// A Z-report of the file that was not imported (a duplicate or an error).
class SkippedZReport {
  const SkippedZReport({
    required this.index,
    required this.prroFiscalNumber,
    required this.zFiscalNumber,
    required this.reason,
    this.docId,
  });

  factory SkippedZReport.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return SkippedZReport(
      index: r.intOr('index', 0),
      prroFiscalNumber: r.stringOr('prroFiscalNumber', ''),
      zFiscalNumber: r.stringOr('zFiscalNumber', ''),
      reason: r.stringOr('reason', ''),
      docId: r.optString('docId'),
    );
  }

  /// Position of the report in the file, from 0.
  final int index;
  final String prroFiscalNumber;
  final String zFiscalNumber;
  final String reason;

  /// The document that already holds this Z-report (idempotent import).
  final String? docId;
}

/// Result of `retail.zReport.import`.
class ZImportResult {
  const ZImportResult({this.created = const [], this.skipped = const []});

  factory ZImportResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ZImportResult(
      created: [
        for (final j in r.mapList('created')) ImportedZReport.fromJson(j),
      ],
      skipped: [
        for (final j in r.mapList('skipped')) SkippedZReport.fromJson(j),
      ],
    );
  }

  final List<ImportedZReport> created;
  final List<SkippedZReport> skipped;

  int get posted => created.where((c) => c.posted).length;
  int get drafts => created.length - posted;

  /// The result updated to the current state of the documents: [states] maps a
  /// document id to whether the document is posted.
  ZImportResult withPosted(Map<String, bool> states) => ZImportResult(
    created: [
      for (final c in created)
        if (states[c.id] case final posted?) c.withPosted(posted) else c,
    ],
    skipped: skipped,
  );
}

/// Typed calls of the `retail.*` methods.
class RetailApi {
  const RetailApi(this.rpc);

  final Rpc rpc;

  /// What [importZReports] would do with [json]: the same import with
  /// `dryRun: true` (rolled back). It returns the reports as the server reads
  /// them, their status, problems, skips and the totals of the file.
  Future<ZPreview> previewZReports({
    required String org,
    required String store,
    required String json,
    bool post = true,
  }) async => ZPreview.fromJson(
    asJsonMap(
      await rpc.call(RetailCodes.importMethod, {
        'org': org,
        'store': store,
        'json': json,
        'post': post,
        'dryRun': true,
      }),
      RetailCodes.importMethod,
    ),
  );

  /// Imports the Z-reports of [json] (the file text) into [store]; recognized
  /// reports are posted if [post] is set.
  Future<ZImportResult> importZReports({
    required String org,
    required String store,
    required String json,
    bool post = true,
  }) async => ZImportResult.fromJson(
    asJsonMap(
      await rpc.call(RetailCodes.importMethod, {
        'org': org,
        'store': store,
        'json': json,
        'post': post,
      }),
      RetailCodes.importMethod,
    ),
  );
}

final retailApiProvider = Provider<RetailApi>(
  (ref) => RetailApi(ref.watch(rpcProvider)),
);

/// Key of the preview of a Z-report file for a store ([ZPreview]).
typedef ZPreviewKey = ({String org, String store, String json, bool post});

final zPreviewProvider = FutureProvider.autoDispose
    .family<ZPreview, ZPreviewKey>(
      (ref, key) => ref
          .watch(retailApiProvider)
          .previewZReports(
            org: key.org,
            store: key.store,
            json: key.json,
            post: key.post,
          ),
    );

/// Stores (торгові точки) of an organization.
final retailStoresProvider = FutureProvider.autoDispose
    .family<List<CatalogItem>, String>((ref, org) async {
      // A store created in another tab or by another user appears immediately.
      reloadOnChanges(ref, (c) => c.isCatalog || c.entity == '*');
      final page = await ref
          .watch(apiProvider)
          .catalogList(type: RetailCodes.store, org: org, limit: 200);
      return [
        for (final s in page.items)
          if (!s.deletionMark && !s.isGroup) s,
      ];
    });
