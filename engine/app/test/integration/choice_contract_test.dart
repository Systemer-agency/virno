// Tests the contract's choice links against a running `ledgerd` with the demo
// data.
//
// Skipped unless LEDGER_TEST_URL (or LEDGER_URL) is set, e.g.:
//   ledgerd seed-demo --db demo.db --year 2025
//   ledgerd serve --db demo.db --addr 127.0.0.1:8080
//   LEDGER_TEST_URL=http://127.0.0.1:8080 flutter test test/integration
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

  Future<CatalogItem> find(String type, String name) async {
    final page = await api.catalogList(type: type, org: org, limit: 500);
    return page.items.firstWhere((i) => i.name == name);
  }

  /// `doc.recalculate {changed}` on the raw JSON: the answer with `choiceNotices`.
  Future<JsonMap> recalc(Document doc, List<String> changed) async => asJsonMap(
    await api.rpc.call('doc.recalculate', {
      'doc': doc.toJson(),
      'changed': changed,
    }),
  );

  test('A1–A2: the supplier fills its only purchase contract; another supplier '
      'replaces it with a notice', () async {
    final office = await find('counterparty', 'ТОВ «Офіс-Центр»');
    final sweet = await find('counterparty', 'ТОВ «Солодкий світ»');
    final officeContract = await find('contract', 'Договір оренди офісу № О-1');
    final sweetContract = await find('contract', 'Договір закупівлі № З-1');

    final draft = await api.docNew('trade.purchase_receipt', org);
    final withOffice = draft.withHeaderValue(
      'counterparty',
      office.id,
      repr: office.name,
    );
    final first = await recalc(withOffice, ['counterparty']);
    final header = asJsonMap(first['header']);
    expect(header['contract'], officeContract.id);

    final withSweet = Document.fromJson(first)
        .withHeaderValue('counterparty', sweet.id, repr: sweet.name);
    final second = await recalc(withSweet, ['counterparty']);
    expect(asJsonMap(second['header'])['contract'], sweetContract.id);
    final notices = JsonReader(second).notices('choiceNotices');
    expect(notices.map((n) => n.field), contains('contract'));
  }, skip: skip);

  test('A3: a customer gets the sale contract, not the purchase one', () async {
    final office = await find('counterparty', 'ТОВ «Офіс-Центр»');
    final sale = await find('contract', 'Договір поставки № П-4');
    final draft = await api.docNew('trade.sales_invoice', org);
    final answer = await recalc(
      draft.withHeaderValue('counterparty', office.id, repr: office.name),
      ['counterparty'],
    );
    expect(asJsonMap(answer['header'])['contract'], sale.id);
  }, skip: skip);

  test('A4: a contract chosen first fills the counterparty', () async {
    final beta = await find('contract', 'Договір поставки № П-3');
    final draft = await api.docNew('trade.sales_invoice', org);
    final answer = await recalc(
      draft.withHeaderValue('contract', beta.id, repr: beta.name),
      ['contract'],
    );
    expect(
      asJsonMap(answer['header'])['counterparty'],
      beta.data['counterparty'],
    );
  }, skip: skip);
}
