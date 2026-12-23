// Catalog items created for one test run so that hand-computed amounts do
// not depend on the demo data (own item → own FIFO batches, own
// counterparties → no advances to offset).
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/models/models.dart';

import 'live_server.dart';

class TradeFixture {
  TradeFixture._({
    required this.server,
    required this.org,
    required this.month,
    required this.item,
    required this.warehouse,
    required this.supplier,
    required this.purchaseContract,
    required this.customer,
    required this.saleContract,
  });

  final LiveServer server;
  final String org;

  /// First month open for changes (after the demo year's lock).
  final Period month;
  final CatalogItem item;
  final CatalogItem warehouse;
  final CatalogItem supplier;
  final CatalogItem purchaseContract;
  final CatalogItem customer;
  final CatalogItem saleContract;

  /// `YYYY-MM-DD` of [day] in [month].
  String day(int day) =>
      '${month.toString()}-${day.toString().padLeft(2, '0')}';

  static Future<TradeFixture> create(LiveServer server) async {
    final api = server.api;
    final org = await server.orgId();
    final month = await server.openMonth();
    final suffix = LiveServer.uniqueSuffix();
    final unit = await server.findItem('unit', (u) => u.name == 'шт');
    final warehouse = await server.findItem(
      'warehouse',
      (w) => w.data['kind'] == 'WHOLESALE',
    );
    final item = await api.catalogSave(
      'item',
      CatalogItem(
        name: 'Інтеграційний товар $suffix',
        data: {'kind': 'GOODS', 'unit': unit.id, 'vatRate': '20'},
      ),
    );
    Future<CatalogItem> party(String name, String edrpou) => api.catalogSave(
      'counterparty',
      CatalogItem(
        name: '$name $suffix',
        data: {
          'kind': 'LEGAL',
          'edrpou': edrpou,
          'vatPayer': true,
          'ipn': '${edrpou}1234',
        },
      ),
    );
    final digits = suffix.codeUnits.fold<int>(
      0,
      (a, c) => (a * 31 + c) % 1000000,
    );
    final supplier = await party(
      'ТОВ «Постачальник»',
      '3${digits.toString().padLeft(6, '0')}1',
    );
    final customer = await party(
      'ТОВ «Покупець»',
      '3${digits.toString().padLeft(6, '0')}2',
    );
    Future<CatalogItem> contract(CatalogItem cp, String kind, String no) =>
        api.catalogSave(
          'contract',
          CatalogItem(
            name: 'Договір № $no',
            data: {
              'org': org,
              'counterparty': cp.id,
              'kind': kind,
              'number': no,
              'date': month.fromIso,
              'paymentDays': 10,
              'vatMode': 'INCLUDED',
            },
          ),
        );
    return TradeFixture._(
      server: server,
      org: org,
      month: month,
      item: item,
      warehouse: warehouse,
      supplier: supplier,
      purchaseContract: await contract(supplier, 'PURCHASE', 'З-$suffix'),
      customer: customer,
      saleContract: await contract(customer, 'SALE', 'П-$suffix'),
    );
  }

  /// Purchase of [qty] × [price] (VAT included) of [item], not saved.
  Future<Document> purchaseDraft({
    required String qty,
    required String price,
    int dayOfMonth = 5,
  }) async {
    final draft = await server.api.docNew('trade.purchase_receipt', org);
    return draft
        .copyWith(date: day(dayOfMonth))
        .withHeaderValue('counterparty', supplier.id)
        .withHeaderValue('contract', purchaseContract.id)
        .withHeaderValue('warehouse', warehouse.id)
        .withHeaderValue('vatMode', 'INCLUDED')
        .withRowInserted('goods', 0, {
          'item': item.id,
          'qty': qty,
          'price': price,
          'vatRate': '20',
        });
  }

  /// Sale of [qty] × [price] (VAT included) of [item], not saved.
  Future<Document> saleDraft({
    required String qty,
    required String price,
    int dayOfMonth = 10,
  }) async {
    final draft = await server.api.docNew('trade.sales_invoice', org);
    return draft
        .copyWith(date: day(dayOfMonth))
        .withHeaderValue('counterparty', customer.id)
        .withHeaderValue('contract', saleContract.id)
        .withHeaderValue('warehouse', warehouse.id)
        .withHeaderValue('vatMode', 'INCLUDED')
        .withRowInserted('goods', 0, {
          'item': item.id,
          'qty': qty,
          'price': price,
          'vatRate': '20',
        });
  }
}
