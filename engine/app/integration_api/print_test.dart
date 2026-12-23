// Print forms against a live ledgerd with the demo data: the client's models,
// LedgerApi methods and the PDF openers of the desktop and the web get real
// PDFs from the server over the RPC, which is the only way to print: there is
// no `GET /print/…` and no print ticket.
@Tags(['integration'])
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/formatters.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/file_saver_browser.dart';
import 'package:oblik/features/print/pdf_opener.dart';
import 'package:oblik/features/print/pdf_platform_io.dart';

import 'support/live_server.dart';

bool _isPdf(List<int> bytes) =>
    bytes.length > 4 && String.fromCharCodes(bytes.take(4)) == '%PDF';

/// A fake page of the web client that records `blob:` addresses and downloads.
class _Browser implements PdfBrowser {
  final urls = <String, Uint8List>{};
  final tabs = <String>[];
  final downloads = <(String, String)>[];

  @override
  String objectUrl(Uint8List bytes, {String type = 'application/pdf'}) {
    final url = 'blob:test/${urls.length + 1}';
    urls[url] = bytes;
    return url;
  }

  @override
  void revokeUrl(String url) {}

  @override
  bool openTab(String url) {
    tabs.add(url);
    return true;
  }

  @override
  void download(String url, String fileName) => downloads.add((url, fileName));

  @override
  bool canShareFile(String fileName, String type) => false;

  @override
  Future<ShareOutcome> shareFile(
    Uint8List bytes,
    String fileName,
    String type,
  ) async => ShareOutcome.unsupported;

  @override
  void offerFile(FileOffer offer) {}
}

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('print forms', () {
    late String org;
    late Period period;
    late List<DocumentTypeMeta> types;
    late DocListItem invoice;

    setUpAll(() async {
      org = await server!.orgId();
      period = Period(await server.demoYear(), 3);
      types = await server.api.documentTypes();
      final page = await server.api.docList(
        org: org,
        types: const ['trade.sales_invoice'],
        from: period.fromIso,
        to: period.toIso,
        status: DocStatus.posted,
        limit: 1,
      );
      expect(page.items, isNotEmpty, reason: 'демо-база без реалізацій');
      invoice = page.items.first;
    });

    test(
      'every document type and report has exactly one default form',
      () async {
        for (final t in types) {
          expect(t.printable, isTrue, reason: t.code);
          expect(t.printForms, isNotEmpty, reason: t.code);
          expect(
            t.printForms.where((f) => f.isDefault),
            hasLength(1),
            reason: t.code,
          );
          expect(t.printForms.last.code, 'generic_document', reason: t.code);
          for (final f in t.printForms) {
            expect(f.label, isNotEmpty, reason: '${t.code}/${f.code}');
          }
        }
        final sales = types.firstWhere((t) => t.code == 'trade.sales_invoice');
        expect(
          PrintFormMeta.defaultOf(sales.printForms)?.code,
          'trade.sales_waybill',
        );
        expect(
          PrintFormMeta.defaultOf(sales.printForms)?.label,
          'Видаткова накладна',
        );

        final reports = await server!.api.reports();
        for (final r in reports) {
          expect(
            r.printForms.where((f) => f.isDefault),
            hasLength(1),
            reason: r.code,
          );
          expect(
            r.printForms.map((f) => f.code),
            contains('generic_report'),
            reason: r.code,
          );
        }
      },
      skip: skip,
    );

    test('print.form.list of a document matches its type metadata', () async {
      final forms = await server!.api.printForms(docId: invoice.id);
      final meta = types.firstWhere((t) => t.code == 'trade.sales_invoice');
      expect(
        forms.map((f) => (f.code, f.label, f.isDefault)),
        // The appendix with the split rows is listed only for a document that
        // has such rows.
        meta.printForms
            .where((f) => f.code != 'split_appendix')
            .map((f) => (f.code, f.label, f.isDefault)),
      );
      final reportForms = await server.api.printForms(report: 'trial_balance');
      expect(reportForms.map((f) => f.code), contains('generic_report'));
    }, skip: skip);

    test('sales invoice: the default form is «Видаткова накладна»', () async {
      final file = await server!.api.printDocument(invoice.id);
      expect(file.isPdf, isTrue);
      expect(file.contentType, 'application/pdf');
      expect(file.pages, greaterThanOrEqualTo(1));
      expect(
        file.fileName,
        'Видаткова накладна ${invoice.number} від ${Fmt.date(invoice.date)}.pdf',
      );
      // Same document, same bytes.
      final again = await server.api.printDocument(
        invoice.id,
        form: 'trade.sales_waybill',
      );
      expect(again.bytes, file.bytes);

      final generic = await server.api.printDocument(
        invoice.id,
        form: 'generic_document',
      );
      expect(generic.isPdf, isTrue);
      expect(generic.fileName, endsWith('.pdf'));
      expect(generic.fileName, contains(invoice.number));
      expect(generic.bytes, isNot(file.bytes));
    }, skip: skip);

    test('unknown form: RPC 1004', () async {
      await expectLater(
        server!.api.printDocument(invoice.id, form: 'no_such_form'),
        throwsA(
          isA<RpcException>().having(
            (e) => e.code,
            'code',
            RpcErrorCode.notFound,
          ),
        ),
      );
    }, skip: skip);

    test(
      'report: print.report gives the same PDF for the same report',
      () async {
        final params = {'org': org, 'from': period.fromIso, 'to': period.toIso};
        final target = ReportPrint('trial_balance', {
          ...params,
          r'org$': 'ignored',
        });
        expect(target.params, params);
        final file = await server!.api.printReport(target.code, target.params);
        expect(file.isPdf, isTrue);
        expect(file.pages, greaterThanOrEqualTo(1));
        expect(file.fileName, startsWith('Оборотно-сальдова відомість'));
        expect(file.fileName, endsWith('.pdf'));

        final again = await server.api.printReport(target.code, target.params);
        expect(again.fileName, file.fileName);
        expect(again.bytes, file.bytes);
      },
      skip: skip,
    );

    test(
      'web opener: the RPC PDF as a blob: tab, saved under its name',
      () async {
        final rpcFile = await server!.api.printDocument(invoice.id);
        final browser = _Browser();
        final opened = await BlobPdfOpener(
          api: server.api,
          browser: browser,
        ).openSavable(DocumentPrint(invoice.id));
        expect(browser.tabs, hasLength(1));
        expect(browser.urls[browser.tabs.single], rpcFile.bytes);
        opened.save();
        expect(browser.downloads.single, (
          browser.tabs.single,
          safePdfFileName(rpcFile.fileName),
        ));
      },
      skip: skip,
    );

    test('desktop opener saves the server PDF to the temp folder', () async {
      final launched = <String>[];
      final opener = FilePdfOpener(
        api: server!.api,
        writeFile: writeTempPdf,
        launch: (path) async {
          launched.add(path);
          return true;
        },
      );
      final message = await opener.open(DocumentPrint(invoice.id));
      final name =
          'Видаткова накладна ${invoice.number} від ${Fmt.date(invoice.date)}.pdf';
      expect(launched, hasLength(1));
      final file = File(launched.single);
      addTearDown(() {
        if (file.existsSync()) file.deleteSync();
      });
      expect(file.path, endsWith('${Platform.pathSeparator}$name'));
      // Its own folder for each print.
      expect(
        file.path,
        startsWith(
          '${Directory.systemTemp.path}${Platform.pathSeparator}chekchek-print-',
        ),
      );
      final bytes = Uint8List.fromList(file.readAsBytesSync());
      expect(_isPdf(bytes), isTrue);
      expect(message, startsWith('Відкрито «$name»'));
    }, skip: skip);
  });
}
