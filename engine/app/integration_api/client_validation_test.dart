// Client-side form checks (LIVR rules of `meta.*.livr`, dart-livr) against a
// live ledgerd: for every document type, a value of the wrong format in each
// numeric field gives on the client exactly the path and the Ukrainian text
// that the server returns with error 1001, and a valid new document passes both
// checks.
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/validation/form_validation.dart';

import 'support/live_server.dart';

const _numeric = {
  FieldKind.amount,
  FieldKind.qty,
  FieldKind.price,
  FieldKind.rate,
  FieldKind.int_,
  FieldKind.decimal,
};

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('client validation = server validation', () {
    late List<DocumentTypeMeta> types;
    late String org;
    late String date;

    setUpAll(() async {
      types = await server!.api.documentTypes();
      org = await server.orgId();
      date = (await server.openMonth()).fromIso;
    });

    test('every document type publishes rules that compile on the client', () {
      for (final t in types) {
        expect(t.livrSave, isNotNull, reason: t.code);
        expect(t.livrPost, isNotNull, reason: t.code);
      }
      final catalogs = server!.api.catalogTypes();
      return catalogs.then((list) {
        for (final c in list) {
          expect(c.livrItem, isNotNull, reason: c.code);
        }
      });
    });

    test('format errors of numeric fields read the same', () async {
      var compared = 0;
      for (final t in types.where((t) => t.editable)) {
        final Document fresh;
        try {
          fresh = await server!.api.docNew(t.code, org, date: date);
        } on RpcException {
          continue; // a type that cannot be created here (e.g. needs a basis)
        }
        final header = {...fresh.header};
        for (final f in t.fields) {
          if (_numeric.contains(f.kind) && !f.readOnly) header[f.name] = 'x1';
        }
        final tables = {
          for (final e in fresh.tables.entries) e.key: [...e.value],
        };
        for (final table in t.tables) {
          final row = <String, Object?>{
            for (final f in table.fields)
              if (_numeric.contains(f.kind) && !f.readOnly) f.name: 'x1',
          };
          if (row.isNotEmpty) tables[table.name] = [row];
        }
        final broken = fresh.copyWith(
          date: date,
          header: header,
          tables: tables,
        );
        final client = {
          for (final m in validateDocument(t, broken, post: false))
            m.field: m.message,
        };
        if (client.isEmpty) continue;
        try {
          await server.api.docSave(broken);
          fail('${t.code}: сервер записав документ з помилками формату');
        } on RpcException catch (e) {
          expect(
            e.code,
            RpcErrorCode.validation,
            reason: '${t.code} (${broken.date}): $e',
          );
          final serverMessages = {
            for (final m in e.messages)
              if (client.containsKey(m.field)) m.field: m.message,
          };
          expect(serverMessages, client, reason: t.code);
          compared += client.length;
        }
      }
      expect(compared, greaterThan(0));
    });

    test('a new document of every type passes the save rules', () async {
      for (final t in types.where((t) => t.editable)) {
        final Document fresh;
        try {
          fresh = await server!.api.docNew(t.code, org, date: date);
        } on RpcException {
          continue;
        }
        expect(
          validateDocument(t, fresh, post: false),
          isEmpty,
          reason: t.code,
        );
      }
    });
  }, skip: skip);
}
