// The migration from BAS / 1С against a live ledgerd: analyzing and previewing
// a list of counterparties writes nothing, and the template is a workbook.
@Tags(['integration'])
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/migration/migration_api.dart';
import 'package:oblik/features/migration/migration_models.dart';

import 'support/live_server.dart';

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  final file = MigrationFile(
    name: 'counterparties.csv',
    bytes: Uint8List.fromList(
      utf8.encode(
        'Найменування;Код за ЄДРПОУ\nТОВ «Тест перенесення»;45200114\n',
      ),
    ),
  );

  test('analyze and preview recognize the list and write nothing', () async {
    final api = MigrationApi(server!.rpc);
    final orgs = await server.api.catalogList(type: 'organization');
    final org = orgs.items.first.id!;
    final analysis = await api.analyze(org: org, files: [file]);
    expect(analysis.single.format, 'csv');
    expect(analysis.single.sheets.single.kind, 'counterparties');
    final before = await server.api.catalogList(
      type: 'counterparty',
      search: 'Тест перенесення',
    );
    final report = await api.preview(
      org: org,
      date: null,
      files: [file],
      choices: const MigrationChoices(),
    );
    expect(report.errors, isEmpty);
    expect(report.hash, hasLength(64));
    final after = await server.api.catalogList(
      type: 'counterparty',
      search: 'Тест перенесення',
    );
    expect(after.items.length, before.items.length);
  }, skip: skip);

  test('the template is an XLSX workbook', () async {
    final t = await MigrationApi(server!.rpc).template();
    expect(t.fileName, endsWith('.xlsx'));
    expect(t.bytes.take(2), [0x50, 0x4B]);
  }, skip: skip);
}
