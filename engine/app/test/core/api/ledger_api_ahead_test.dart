// The calls of a document form that are made together with `doc.get`: sent
// immediately, their responses taken once by the panels, and never older than a
// save of the document.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/api/ledger_api.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

/// A transport that answers each call when the test says so.
class _Rpc implements Rpc {
  final sent = <String>[];
  final _answers = <String, Completer<Object?>>{};

  @override
  Future<Object?> call(String method, [JsonMap? params]) {
    sent.add(method);
    return (_answers[method] = Completer<Object?>()).future;
  }

  void answer(String method, Object? value) =>
      _answers[method]!.complete(value);

  @override
  Future<List<RpcOutcome>> batch(List<RpcRequest> requests) =>
      throw UnimplementedError();
}

void main() {
  test('the companions of the form go out before the answer of doc.get, and '
      'each panel takes its answer without a second request', () async {
    final rpc = _Rpc();
    final api = LedgerApi(rpc);
    api.formCompanionsAhead('d-1');
    final doc = api.docGet('d-1');
    // All four are on their way while doc.get is not answered.
    expect(rpc.sent, [
      'print.form.list',
      'attachment.list',
      'doc.basedOnOption.list',
      'doc.get',
    ]);
    rpc.answer('doc.basedOnOption.list', <Object?>[]);
    final options = await api.docBasedOnOptions('d-1');
    expect(options, isEmpty);
    // Taken once: the next call is a new request.
    unawaited(api.docBasedOnOptions('d-1'));
    expect(rpc.sent.last, 'doc.basedOnOption.list');
    expect(rpc.sent.where((m) => m == 'doc.basedOnOption.list').length, 2);
    // Different params give a different response: the `print.form.list` of a
    // report is not that of the document.
    unawaited(api.printForms(report: 'r'));
    expect(rpc.sent.where((m) => m == 'print.form.list').length, 2);
    unawaited(doc.then((_) {}, onError: (Object _) {}));
  });

  test('a save of the document drops what was asked ahead of it', () async {
    final rpc = _Rpc();
    final api = LedgerApi(rpc);
    api.formCompanionsAhead('d-1');
    // «Провести» before the menu «Ввести на підставі» has asked.
    unawaited(api.docPost('d-1').then((_) {}, onError: (Object _) {}));
    unawaited(
      api.docBasedOnOptions('d-1').then((_) {}, onError: (Object _) {}),
    );
    // The menu entries are requested again after the posting.
    expect(rpc.sent.where((m) => m == 'doc.basedOnOption.list').length, 2);
  });

  test('an answer nobody takes is dropped after a while', () {
    var at = DateTime(2026, 12, 7, 10);
    RpcAhead.now = () => at;
    addTearDown(() => RpcAhead.now = DateTime.now);
    final rpc = _Rpc();
    final api = LedgerApi(rpc);
    api.formCompanionsAhead('d-1');
    at = at.add(RpcAhead.keep + const Duration(seconds: 1));
    unawaited(
      api.printForms(docId: 'd-1').then((_) {}, onError: (Object _) {}),
    );
    expect(rpc.sent.where((m) => m == 'print.form.list').length, 2);
  });
}
