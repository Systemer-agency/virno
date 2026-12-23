// Integration tests of the Dart client against a running `ledgerd`.
//
// Skipped unless LEDGER_TEST_URL is set, e.g.: ledgerd seed-demo --db demo.db
// --year 2026 ledgerd serve --db demo.db --addr 127.0.0.1:8080
// LEDGER_TEST_URL=http://127.0.0.1:8080 flutter test test/integration
@Tags(['integration'])
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:oblik/core/api/ledger_api.dart';
import 'package:oblik/core/config/server_config.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/change_poller.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

void main() {
  final url =
      Platform.environment['LEDGER_TEST_URL'] ??
      Platform.environment['LEDGER_URL'];
  final skip = url == null
      ? 'LEDGER_URL не задано — ledgerd не запущено'
      : null;

  late http.Client client;
  late LedgerApi api;

  setUpAll(() {
    if (url == null) return;
    client = http.Client();
    api = LedgerApi(
      HttpRpcClient(
        endpoint: ServerConfig.rpcUri(ServerConfig.tryParse(url)!),
        client: client,
      ),
    );
  });

  /// A day after the period lock (the demo year is closed and locked).
  Future<String> openDay(String org) async {
    final lock = asJsonMap(
      await api.rpc.call('period.lock.get', {'org': org}),
    )['lockDate'];
    if (lock is! String) return '2026-03-31';
    final next = DateTime.parse(lock).add(const Duration(days: 1));
    return '${next.year}-${next.month.toString().padLeft(2, '0')}-'
        '${next.day.toString().padLeft(2, '0')}';
  }

  tearDownAll(() {
    if (url != null) client.close();
  });

  test('system.info.get and metadata', () async {
    final info = await api.systemInfo();
    expect(info.version, isNotEmpty);
    final model = MetaModel.fromJson(asJsonMap((await api.metaModel()).value));
    final docs = model.documentTypes;
    expect(docs, isNotEmpty);
    for (final d in docs) {
      expect(d.label, isNotEmpty, reason: d.code);
    }
    final reports = model.reports;
    expect(reports.map((r) => r.code), contains('trial_balance'));
  }, skip: skip);

  test('batch combines metadata calls', () async {
    final out = await api.rpc.batch(const [
      RpcRequest('meta.catalogTypes'),
      RpcRequest('meta.documentTypes'),
      RpcRequest('no.such.method'),
    ]);
    expect(out[0].isError, isFalse);
    expect(out[1].isError, isFalse);
    expect(out[2].error!.code, RpcErrorCode.methodNotFound);
  }, skip: skip);

  test('organizations and trial balance are consistent', () async {
    final orgs = await api.catalogList(type: 'organization');
    expect(orgs.items, isNotEmpty, reason: 'запустіть ledgerd seed-demo');
    final info = await api.systemInfo();
    final year = (info.today ?? '2026').substring(0, 4);
    final tb = await api.reportRun('trial_balance', {
      'org': orgs.items.first.id,
      'from': '$year-01-01',
      'to': '$year-12-31',
    });
    expect(tb.columns, isNotEmpty);
    // Double entry: total debit turnover equals total credit turnover.
    final dr = tb.totals['turnDr'];
    final cr = tb.totals['turnCr'];
    if (dr != null && cr != null) {
      expect(Decimal.parse(dr.toString()), Decimal.parse(cr.toString()));
    }
  }, skip: skip);

  test('document journal and document round trip', () async {
    final orgs = await api.catalogList(type: 'organization');
    final list = await api.docList(org: orgs.items.first.id, limit: 5);
    if (list.items.isEmpty) return;
    final doc = await api.docGet(list.items.first.id);
    expect(doc.id, list.items.first.id);
    final recalculated = await api.docRecalc(doc);
    expect(recalculated.totals.keys, doc.totals.keys);
    final movements = await api.docMovements(doc.id!);
    if (doc.status == DocStatus.posted) {
      expect(movements.isEmpty, isFalse);
    }
  }, skip: skip);

  test('manual operation: new → recalc → post → movements → unpost', () async {
    final orgs = await api.catalogList(type: 'organization');
    expect(orgs.items, isNotEmpty, reason: 'потрібна хоча б одна організація');
    final org = orgs.items.first.id!;
    final draft = await api.docNew('manual_operation', org);
    expect(draft.isNew, isTrue);
    expect(draft.id, isNotNull); // the server assigns the id up front
    final filled = draft
        .copyWith(
          date: await openDay(org),
          comment: 'Інтеграційний тест клієнта',
        )
        .withRowInserted('entries', 0, {
          'dr': '301',
          'cr': '311',
          'amount': '100.00',
          'content': 'Переказ у касу',
        });
    final recalculated = await api.docRecalc(filled);
    expect(recalculated.rows('entries').single['amount'], '100.00');
    final posted = await api.docSave(recalculated, post: true);
    expect(posted.isNew, isFalse);
    expect(posted.isPosted, isTrue);
    expect(posted.number, startsWith('РО-'));
    final movements = await api.docMovements(posted.id!);
    expect(movements.gl, hasLength(1));
    expect(movements.gl.single.dr, '301');
    expect(movements.gl.single.cr, '311');
    expect(Decimal.parse(movements.gl.single.amount), Decimal.parse('100.00'));
    final versions = await api.docVersions(posted.id!);
    expect(versions, isNotEmpty);
    final unposted = await api.docUnpost(posted.id!);
    expect(unposted.isPosted, isFalse);
    expect((await api.docMovements(posted.id!)).gl, isEmpty);
    final marked = await api.docMarkDeleted(posted.id!, true);
    expect(marked.deletionMark, isTrue);
  }, skip: skip);

  test('validation errors carry field paths', () async {
    final orgs = await api.catalogList(type: 'organization');
    final org = orgs.items.first.id!;
    final draft = (await api.docNew(
      'manual_operation',
      org,
    )).copyWith(date: await openDay(org));
    final bad = draft.withRowInserted('entries', 0, {
      'dr': '301',
      'amount': '5.00',
    });
    try {
      await api.docSave(bad, post: true);
      fail('очікувалася помилка перевірки');
    } on RpcException catch (e) {
      expect(e.isValidation, isTrue);
      expect(e.messages.map((m) => m.field), anyElement(contains('entries')));
    }
  }, skip: skip);

  test('the poll of changes reaches the server', () async {
    final n = ChangePoller(
      rpc: HttpRpcClient(
        endpoint: ServerConfig.rpcUri(ServerConfig.tryParse(url!)!),
      ),
    )..start();
    addTearDown(n.dispose);
    final status = await n.statusChanges
        .firstWhere((s) => s == LiveStatus.connected)
        .timeout(const Duration(seconds: 5));
    expect(status, LiveStatus.connected);
  }, skip: skip);

  test('errors are typed', () async {
    await expectLater(
      api.docGet('00000000-0000-7000-8000-000000000000'),
      throwsA(
        isA<RpcException>().having((e) => e.isNotFound, 'notFound', isTrue),
      ),
    );
  }, skip: skip);
}
