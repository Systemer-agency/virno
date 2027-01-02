// The picture of a document: the one its module draws, else that of its section in
// the menu of the server; the same wherever the document is shown.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/documents/document_picture.dart';

import '../../support/fixtures.dart';
import '../../support/fixtures_sections.dart';
import '../../support/test_app.dart';

void main() {
  testWidgets(
    'the one its module draws, else that of its section; a closing of a '
    'month and a type without a section have their own',
    (tester) async {
      final rpc = standardRpc()
        ..onValue('meta.sections', recordedSections('trade'));
      final app = await pumpApp(tester, rpc);
      final pictureOf = app.container.read(documentPictureProvider);
      expect(
        {
          for (final type in [
            // drawn by modules
            'trade.sales_invoice',
            'cash.bank_receipt',
            // of a section
            'trade.supplier_return',
            'assets.commissioning',
            'month_closing',
            'no.such_document',
          ])
            type: pictureOf(type),
        },
        {
          'trade.sales_invoice': GlassIcons.docSale,
          'cash.bank_receipt': GlassIcons.docBankIn,
          'trade.supplier_return': GlassIcons.purchases,
          'assets.commissioning': GlassIcons.assets,
          'month_closing': GlassIcons.closing,
          'no.such_document': GlassIcons.desk,
        },
      );
    },
  );

  testWidgets(
    'a build without the modules shows the pictures of the sections',
    (tester) async {
      final rpc = standardRpc()
        ..onValue('meta.sections', recordedSections('trade'));
      final app = await pumpApp(tester, rpc, modules: const []);
      final pictureOf = app.container.read(documentPictureProvider);
      expect(pictureOf('trade.sales_invoice'), GlassIcons.sales);
      expect(pictureOf('cash.bank_receipt'), GlassIcons.bank);
    },
  );
}
