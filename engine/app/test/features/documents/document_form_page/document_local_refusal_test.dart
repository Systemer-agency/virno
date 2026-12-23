// A rejection that the form finds by the rules of its type, before any request
// («Провести» with an empty required field), is the last error of the screen
// context, just as a server rejection is: `local: true`, the method the form
// would have called, the code 1001, the text of the banner, the paths of the
// fields as the server sends them. A newer failed call replaces it, as it
// replaces a server one.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/diagnostics/client_diagnostics.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/shell/screen_context.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/livr_meta.dart';
import '../../../support/test_app.dart';

/// An invoice without a counterparty and with a row without an item.
JsonMap _incomplete() {
  final doc = invoiceJson();
  final header = asJsonMap(doc['header'])
    ..remove('counterparty')
    ..remove(r'counterparty$');
  final goods = [
    for (final r in asJsonList(asJsonMap(doc['tables'])['goods']))
      {...asJsonMap(r)}
        ..remove('item')
        ..remove(r'item$'),
  ];
  return {
    ...doc,
    'header': header,
    'tables': {...asJsonMap(doc['tables']), 'goods': goods},
  };
}

FakeRpc _rpc() => standardRpc()
  // The failed calls of the server reach the diagnostics, as in the app.
  ..diagnostics = ClientDiagnostics.instance
  ..onValue('meta.documentTypes', [
    for (final t in documentTypes) withDocumentLivr(t),
  ])
  ..onValue('doc.get', _incomplete())
  ..onError(
    'doc.save',
    const RpcException(
      code: RpcErrorCode.businessRule,
      message: 'Період закрито для документів продажу',
    ),
  );

ScreenCallError? _lastError(TestApp app) =>
    app.container.read(screenContextProvider).read().lastError;

void main() {
  testWidgets('«Провести» with an empty required field: the last error of the '
      'screen context is the form\'s own refusal — local, doc.save, 1001, '
      'the paths of the fields, the text of the banner', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    expect(_lastError(app), isNull);
    await form.post();
    expect(rpc.count('doc.save'), 0, reason: 'nothing is sent');
    final error = _lastError(app)!;
    expect(error.local, isTrue);
    expect(error.method, 'doc.save');
    expect(error.code, RpcErrorCode.validation);
    expect(error.kind, 'VALIDATION');
    expect(error.message, form.errorNote.message);
    expect(error.requestId, isNull);
    expect(
      [for (final f in error.fields) f.fieldPath],
      ['counterparty', 'goods[0].item'],
    );
    final json = error.toJson();
    expect(json['local'], isTrue);
    expect(json['code'], 1001);
    expect(asJsonList(json['fields']).map((f) => asJsonMap(f)['field']), [
      'counterparty',
      'goods[0].item',
    ]);

    // A later rejection from the server replaces it, as any newer one does.
    await form.save();
    expect(rpc.count('doc.save'), 1);
    final next = _lastError(app)!;
    expect(next.local, isFalse);
    expect(next.method, 'doc.save');
    expect(next.code, RpcErrorCode.businessRule);
    expect(next.toJson().containsKey('local'), isFalse);
  });

  testWidgets('a module that listens hears the refusal of the form, as it '
      'hears one of the server — and the same refusal again, pressed once '
      'more', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final reader = app.container.read(screenContextProvider);
    final heard = <ScreenCallError?>[];
    void listener() => heard.add(reader.read().lastError);
    reader.changes.addListener(listener);
    addTearDown(() => reader.changes.removeListener(listener));
    final form = app.documentForm;
    await form.post();
    expect(heard, hasLength(1));
    expect(heard.single!.local, isTrue);
    await form.post();
    expect(heard, hasLength(2), reason: 'a new refusal, a new news');
    expect(heard.last!.local, isTrue);
    expect(rpc.count('doc.save'), 0);
  });
}
