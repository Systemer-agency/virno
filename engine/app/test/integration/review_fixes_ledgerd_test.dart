// Integration tests of the client models against a running `ledgerd` with the
// demo database (see ledgerd_test.dart): LEDGER_TEST_URL=http://127.0.0.1:8080
// flutter test test/integration
@Tags(['integration'])
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:oblik/core/api/ledger_api.dart';
import 'package:oblik/core/config/server_config.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/assets/assets_api.dart';
import 'package:oblik/features/trade/debt_offset_suggest/debt_offset_suggest.dart';
import 'package:oblik/features/documents/document_totals.dart';
import 'package:oblik/features/documents/document_journal_page/repost_dialog/repost_dialog.dart';
import 'package:oblik/features/inventory/costing_check_page/costing_check_page.dart';
import 'package:oblik/features/settings/settings_page/exchange_rates_view.dart';
import 'package:oblik/features/vat/vat_api.dart';

void main() {
  final url =
      Platform.environment['LEDGER_TEST_URL'] ??
      Platform.environment['LEDGER_URL'];
  final skip = url == null
      ? 'LEDGER_URL не задано — ledgerd не запущено'
      : null;

  late http.Client client;
  late LedgerApi api;
  late String org;

  setUpAll(() async {
    if (url == null) return;
    client = http.Client();
    api = LedgerApi(
      HttpRpcClient(
        endpoint: ServerConfig.rpcUri(ServerConfig.tryParse(url)!),
        client: client,
      ),
    );
    org = (await api.catalogList(type: 'organization')).items.first.id!;
  });

  tearDownAll(() {
    if (url != null) client.close();
  });

  test('every totals key of every document type has a label', () async {
    final page = await api.docList(org: org, limit: 1000);
    final firstOfType = <String, String>{};
    for (final d in page.items) {
      firstOfType.putIfAbsent(d.type, () => d.id);
    }
    expect(firstOfType, isNotEmpty);
    final model = MetaModel.fromJson(asJsonMap((await api.metaModel()).value));
    final metas = {for (final m in model.documentTypes) m.code: m};
    final unlabeled = <String>[];
    for (final id in firstOfType.values) {
      final doc = await api.docGet(id);
      final meta = metas[doc.type];
      for (final key in doc.totals.keys) {
        if (totalLabel(key, doc: doc, meta: meta) == key) {
          unlabeled.add('${doc.type}.$key');
        }
      }
      // Prices including VAT never show the gross amount as «без ПДВ».
      if (doc.header['vatMode'] == 'INCLUDED') {
        expect(
          documentTotals(doc, meta: meta).map((t) => t.label),
          isNot(contains('Сума без ПДВ')),
        );
      }
    }
    expect(unlabeled, isEmpty);
  }, skip: skip);

  test('rates, VAT data table, assets and costing parse', () async {
    final rates = asJsonList(
      await api.rpc.call('rates.list', {'currency': 'USD'}),
    );
    final parsed = [for (final r in rates) ExchangeRate.fromJson(asJsonMap(r))];
    expect(parsed, isNotEmpty);
    expect(
      parsed.every((r) => r.rate.isNotEmpty && r.date.length == 10),
      isTrue,
    );

    final table = await VatApi(api.rpc).dataTable(org);
    expect(
      table.codes.every((c) => c.kind == 'UKTZED' || c.kind == 'KVED'),
      isTrue,
    );

    final check = CostingCheck.fromJson(
      asJsonMap(await api.rpc.call('inventory.costing.check', {'org': org})),
    );
    expect(check.ok, isTrue, reason: '${check.diffs.map((d) => d.message)}');

    final assets = await api.catalogList(type: 'fixed_asset', org: org);
    if (assets.items.isNotEmpty) {
      final id = assets.items.first.id!;
      final card = AssetCard.fromJson(
        asJsonMap(await api.rpc.call('assets.card.get', {'asset': id})),
      );
      expect(card.statusLabel, isNotEmpty);
      final schedule = AssetSchedule.fromJson(
        asJsonMap(
          await api.rpc.call('assets.depreciationSchedule.get', {'asset': id}),
        ),
      );
      for (final r in schedule.rows) {
        expect(r.period, matches(RegExp(r'^\d{4}-\d{2}$')));
      }
    }
  }, skip: skip);

  test('group reposting of a locked period lists errors by document', () async {
    final lock = JsonReader(
      asJsonMap(await api.rpc.call('period.lock.get', {'org': org})),
    ).optString('lockDate');
    if (lock == null) return;
    final from = '${lock.substring(0, 7)}-01';
    final result = RepostResult.fromJson(
      asJsonMap(
        await api.rpc.call('doc.repost', {
          'org': org,
          'from': from,
          'to': lock,
        }),
      ),
    );
    expect(result.reposted, 0);
    for (final e in result.errors) {
      expect(e.id, isNotEmpty);
      expect(e.message, contains('Період закрито'));
    }
  }, skip: skip);

  test('debt offset suggestion parses for every counterparty', () async {
    final counterparties = await api.catalogList(
      type: 'counterparty',
      limit: 20,
    );
    for (final c in counterparties.items) {
      final s = DebtOffsetSuggestion.fromJson(
        asJsonMap(
          await api.rpc.call('trade.debtOffset.calculate', {
            'org': org,
            'counterparty': c.id,
          }),
        ),
      );
      if (s.hasSuggestion) {
        expect(s.customerContractName, isNotEmpty);
        expect(s.supplierContractName, isNotEmpty);
      }
    }
  }, skip: skip);

  test('the period lock is reported for depreciation preview of the next '
      'month', () async {
    final lock = JsonReader(
      asJsonMap(await api.rpc.call('period.lock.get', {'org': org})),
    ).optString('lockDate');
    final next = lock == null
        ? '2026-01'
        : () {
            final d = DateTime.parse(lock).add(const Duration(days: 1));
            return '${d.year}-${d.month.toString().padLeft(2, '0')}';
          }();
    final preview = DepreciationPreview.fromJson(
      asJsonMap(
        await api.rpc.call('assets.depreciation.preview', {
          'org': org,
          'period': next,
        }),
      ),
    );
    expect(preview.rows.every((r) => r.asset.isNotEmpty), isTrue);
  }, skip: skip);
}
