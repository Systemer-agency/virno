// Files of contracts and documents through the client's AttachmentsApi against
// a live ledgerd with the demo data: a scan of a contract is attached, listed,
// read back byte for byte and marked; a sale under the contract lists it «з
// договору»; the server rejects a wrong type.
@Tags(['integration'])
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/attachments/attachments_api.dart';

import 'support/live_server.dart';

/// A one-page PDF (the signature `%PDF-` is what the server checks).
final _pdf = Uint8List.fromList(
  utf8.encode(
    '%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n',
  ),
);

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;
  final suffix = LiveServer.uniqueSuffix();

  group('attachments', () {
    test(
      'a contract keeps its scan; a sale of the contract shows it',
      () async {
        final api = server!.api;
        final files = AttachmentsApi(server.rpc);
        final org = await server.orgId();
        final types = await api.catalogTypes();
        final contractType = types.firstWhere((t) => t.code == 'contract');
        expect(contractType.attachments?.inDocuments, 'з договору');
        final docTypes = await api.documentTypes();
        final sale = docTypes.firstWhere(
          (t) => t.code == 'trade.sales_invoice',
        );
        expect(sale.attachments?.fromFields, contains('contract'));

        // A posted sale of the demo year with a contract.
        final page = await api.docList(
          types: ['trade.sales_invoice'],
          org: org,
          status: DocStatus.posted,
          limit: 50,
        );
        Document? doc;
        for (final item in page.items) {
          final d = await api.docGet(item.id);
          if (d.header['contract'] is String) {
            doc = d;
            break;
          }
        }
        expect(doc, isNotNull, reason: 'демо-рік має реалізацію за договором');
        final contract = doc!.header['contract'] as String;

        final name = 'Скан договору $suffix.pdf';
        final added = await files.create(contract, [PickedFile(name, _pdf)]);
        expect(added.single.name, name);
        expect(added.single.mime, 'application/pdf');
        expect(added.single.size, _pdf.length);

        final own = await files.list(contract);
        expect(own.items.map((f) => f.name), contains(name));
        expect(own.limits.extensions, containsAll(['pdf', 'jpg', 'png']));

        final read = await files.get(added.single.id);
        expect(read.bytes, _pdf);

        final ofSale = await files.list(doc.id!);
        final inherited = ofSale.items.firstWhere(
          (f) => f.id == added.single.id,
        );
        expect(inherited.source?.label, 'з договору');
        expect(inherited.source?.id, contract);

        final marked = await files.markDeleted(added.single.id, mark: true);
        expect(marked.deletionMark, isTrue);
        final again = await files.get(added.single.id);
        expect(again.bytes, _pdf, reason: 'позначений файл лишається в базі');
        await files.markDeleted(added.single.id, mark: false);
      },
      skip: skip,
    );

    test('a program renamed to .pdf is refused with the field', () async {
      final files = AttachmentsApi(server!.rpc);
      final api = server.api;
      final org = await server.orgId();
      final contracts = await api.catalogList(type: 'contract', org: org);
      final contract = contracts.items.first.id!;
      await expectLater(
        files.create(contract, [
          PickedFile('Акт.pdf', Uint8List.fromList(utf8.encode('MZ program'))),
        ]),
        throwsA(
          isA<RpcException>()
              .having((e) => e.code, 'code', 1001)
              .having(
                (e) => e.message,
                'message',
                contains('вміст не відповідає типу «.pdf»'),
              ),
        ),
      );
    }, skip: skip);
  });
}
