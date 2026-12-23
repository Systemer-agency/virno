import 'dart:convert';
import 'dart:math';
import 'dart:typed_data';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/ui/file_saver.dart';
import 'bank_models.dart';

/// Typed calls to `cash.bankStatement.preview`, `cash.bankStatement.import` and
/// the export of payment instructions, `cash.bankPayments.export`.
class BankApi {
  const BankApi(this.rpc);

  final Rpc rpc;

  JsonMap _params(String org, String bankAccount, Uint8List content) => {
    'org': org,
    'bankAccount': bankAccount,
    'content': base64Encode(content),
    'format': '1c',
  };

  Future<StatementPreview> parseStatement({
    required String org,
    required String bankAccount,
    required Uint8List content,
  }) async => StatementPreview.fromJson(
    asJsonMap(
      await rpc.call(
        'cash.bankStatement.preview',
        _params(org, bankAccount, content),
      ),
      'cash.bankStatement.preview',
    ),
  );

  /// Creates drafts for the new lines (and posts them if [post]). With
  /// [createCounterparties], creates a counterparty for a payer or payee whose
  /// ЄДРПОУ / РНОКПП is not in the database.
  Future<ImportResult> importStatement({
    required String org,
    required String bankAccount,
    required Uint8List content,
    bool post = false,
    bool createCounterparties = false,
  }) async => ImportResult.fromJson(
    asJsonMap(
      await rpc.call('cash.bankStatement.import', {
        ..._params(org, bankAccount, content),
        'createDrafts': true,
        'post': post,
        'createCounterparties': createCounterparties,
      }),
      'cash.bankStatement.import',
    ),
  );

  /// Exports the payment instructions of [bankAccount] for [from]–[to] to a
  /// client-bank file: `ONE_C` («1С — Клієнт банку», windows-1251) or `CSV` by
  /// the template on the account card.
  Future<PaymentsExport> exportPayments({
    required String org,
    required String bankAccount,
    required String from,
    required String to,
    required BankPaymentsExportFormat format,
    String? encoding,
  }) async => PaymentsExport.fromJson(
    asJsonMap(
      await rpc.call('cash.bankPayments.export', {
        'org': org,
        'bankAccount': bankAccount,
        'from': from,
        'to': to,
        'format': format.wire,
        'encoding': ?encoding,
      }),
      'cash.bankPayments.export',
    ),
  );

  /// Marks the payment instructions [documents] of a client-bank file as
  /// exported today in [format] (`cash.bankPayments.setExported`), so that the
  /// next export warns «вже вивантажено». Called once the file is saved.
  Future<void> markPaymentsExported({
    required String org,
    required BankPaymentsExportFormat format,
    required List<String> documents,
  }) async {
    await rpc.call('cash.bankPayments.setExported', {
      'org': org,
      'format': format.wire,
      'documents': documents,
    });
  }

  /// The number of `doc.get` calls in one batch of [loadDocuments]. A statement
  /// for a year creates thousands of documents. A single batch of all of them
  /// would be one request and one response of megabytes, which the server holds
  /// in a single turn of the database (tens of thousands of `doc.get` hung
  /// `serve --data-dir` for minutes). Batches of [loadBatch] go one after
  /// another.
  static const loadBatch = 200;

  /// Loads the created documents in batches of [loadBatch]. A document that
  /// fails to load is returned as an error keyed by its id, so the list stays
  /// complete. This also covers the documents of a batch that fails as a whole
  /// (connection, server): the documents have already been created, and the
  /// batches loaded before and after it are not lost.
  Future<List<({String id, Document? doc, String? error})>> loadDocuments(
    List<String> ids,
  ) async {
    final out = <({String id, Document? doc, String? error})>[];
    for (var start = 0; start < ids.length; start += loadBatch) {
      final part = ids.sublist(start, min(start + loadBatch, ids.length));
      final List<RpcOutcome> outcomes;
      try {
        outcomes = await rpc.batch([
          for (final id in part) RpcRequest('doc.get', {'id': id}),
        ]);
      } on RpcException catch (e) {
        out.addAll([
          for (final id in part) (id: id, doc: null, error: e.message),
        ]);
        continue;
      }
      for (var i = 0; i < part.length; i++) {
        if (outcomes[i].error case final e?) {
          out.add((id: part[i], doc: null, error: e.message));
        } else {
          out.add((
            id: part[i],
            doc: Document.fromJson(asJsonMap(outcomes[i].value, 'doc.get')),
            error: null,
          ));
        }
      }
    }
    return out;
  }
}

/// Saves the bytes of a file the user downloads (the file for the
/// client-bank): the browser's download on web, the Downloads folder on
/// desktop. Tests replace it.
typedef BankFileSaver = Future<String> Function(
  String fileName,
  List<int> bytes, {
  String mimeType,
});

final bankFileSaverProvider = Provider<BankFileSaver>((ref) => saveBytesFile);

final bankApiProvider = Provider<BankApi>(
  (ref) => BankApi(ref.watch(rpcProvider)),
);

/// What `cash.bankStatement.preview` recognises: the organization, the
/// bank account and the content of the chosen file.
typedef StatementSource = ({String org, String bankAccount, Uint8List content});

/// The recognised statement of [StatementSource]; `ref.invalidate` parses it
/// again («Розпізнати ще раз»).
final statementPreviewProvider = FutureProvider.autoDispose
    .family<StatementPreview, StatementSource>(
      (ref, s) => ref
          .watch(bankApiProvider)
          .parseStatement(
            org: s.org,
            bankAccount: s.bankAccount,
            content: s.content,
          ),
    );
