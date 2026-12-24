import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/api/ledger_api.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/file_saver_browser.dart';
import 'package:oblik/core/ui/pwa/app_window.dart';
import 'package:oblik/features/print/pdf_platform_io.dart';
import 'package:oblik/features/print/print_actions.dart';
import 'package:oblik/core/ui/actions/app_commands.dart';
import 'package:oblik/features/print/print_intent.dart';
import 'package:oblik/shell/routes.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_file_browser.dart';
import '../../support/fake_rpc.dart';
import 'print_button_harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

/// Minimal bytes with the PDF signature.
final _pdf = Uint8List.fromList(utf8.encode('%PDF-1.7\n%test\n%%EOF\n'));

const _invoiceFile = 'Видаткова накладна РН-000012 від 15.03.2026.pdf';

const _invoiceForms = [
  {
    'code': 'trade.sales_waybill',
    'label': 'Видаткова накладна',
    'default': true,
  },
  {
    'code': 'generic_document',
    'label': 'Документ (загальна форма)',
    'default': false,
  },
];

const _reportForms = [
  {'code': 'generic_report', 'label': 'Звіт (загальна форма)', 'default': true},
];

/// Metadata as a server with the print module sends it: the sales invoice
/// has its own default form, the bank receipt has none (an older module).
List<JsonMap> _documentTypes() => [
  {...salesInvoiceMeta, 'printForms': _invoiceForms},
  for (final t in documentTypes.skip(1)) {...t, 'printable': false},
];

List<JsonMap> _reports() => [
  for (final r in reportsMeta) {...r, 'printForms': _reportForms},
];

JsonMap _printed(String fileName, {int pages = 1}) => {
  'fileName': fileName,
  'contentType': 'application/pdf',
  'pages': pages,
  'base64': base64Encode(_pdf),
};

FakeRpc _rpc({String status = 'POSTED'}) => standardRpc()
  ..onValue('meta.documentTypes', _documentTypes())
  ..onValue('meta.reports', _reports())
  ..onValue('doc.get', invoiceJson(status: status))
  ..on('doc.save', (p) {
    final doc = recalcInvoice(asJsonMap(p['doc']));
    final number = doc['number']?.toString() ?? '';
    return {
      ...doc,
      'number': number.isEmpty ? 'РН-000013' : number,
      'version': ((doc['version'] as int?) ?? 0) + 1,
      'status': p['post'] == true ? 'POSTED' : 'DRAFT',
    };
  })
  ..on('print.document', (p) {
    final generic = p['form'] == 'generic_document';
    final number = p['id'] == invoiceId ? 'РН-000012' : 'РН-000013';
    return _printed(
      generic
          ? 'Реалізація товарів і послуг $number від 15.03.2026.pdf'
          : 'Видаткова накладна $number від 15.03.2026.pdf',
    );
  })
  ..on(
    'print.report',
    (p) => _printed('Оборотно-сальдова відомість 01.03.2026–31.03.2026.pdf'),
  )
  ..onValue('report.run', trialBalanceResult);

/// Desktop opener with the file system and the viewer replaced.
class _Desktop {
  final written = <String, Uint8List>{};
  final launched = <String>[];
  bool viewerWorks = true;

  PdfOpener opener(LedgerApi api) => FilePdfOpener(
    api: api,
    writeFile: (name, bytes) async {
      written[name] = bytes;
      return 'virno-print/$name';
    },
    launch: (path) async {
      launched.add(path);
      return viewerWorks;
    },
  );
}

/// The browser of the web client with `blob:` addresses, tabs and downloads
/// recorded.
typedef _Browser = FakeFileBrowser;

Future<TestApp> _pumpWeb(
  WidgetTester tester,
  FakeRpc rpc,
  _Browser browser, {
  required String location,
  AppWindow window = AppWindow.desktopTab,
}) {
  debugOfferPdfSave = true;
  addTearDown(() => debugOfferPdfSave = null);
  return pumpApp(
    tester,
    rpc,
    location: location,
    overrides: [
      pdfOpenerProvider.overrideWith(
        (ref) => BlobPdfOpener(
          api: ref.watch(apiProvider),
          browser: browser,
          window: () => window,
        ),
      ),
    ],
  );
}

/// An installed PWA on an iPhone or an iPad.
const _iosApp = AppWindow(device: AppDevice.ios, standalone: true);

/// Chrome on Android, in a tab or installed.
const _android = AppWindow(device: AppDevice.android);

Future<TestApp> _pump(
  WidgetTester tester,
  FakeRpc rpc,
  _Desktop desktop, {
  required String location,
}) => pumpApp(
  tester,
  rpc,
  location: location,
  overrides: [
    pdfOpenerProvider.overrideWith(
      (ref) => desktop.opener(ref.watch(apiProvider)),
    ),
  ],
);

void main() {
  group('models and API', () {
    test('printForms are read from document and report metadata', () {
      final type = DocumentTypeMeta.fromJson(_documentTypes().first);
      expect(type.printForms.map((f) => f.code), [
        'trade.sales_waybill',
        'generic_document',
      ]);
      expect(type.printForms.first.label, 'Видаткова накладна');
      expect(
        PrintFormMeta.defaultOf(type.printForms)?.code,
        'trade.sales_waybill',
      );
      expect(DocumentTypeMeta.fromJson(documentTypes[1]).printForms, isEmpty);
      final report = ReportMeta.fromJson(_reports().first);
      expect(report.printForms.single.isDefault, isTrue);
      // No form marked: the first one is printed by default.
      expect(
        PrintFormMeta.defaultOf(const [
          PrintFormMeta(code: 'a', label: 'А'),
          PrintFormMeta(code: 'b', label: 'Б'),
        ])?.code,
        'a',
      );
      expect(PrintFormMeta.defaultOf(const []), isNull);
    });

    test('PrintedFile decodes base64 and recognizes the PDF signature', () {
      final f = PrintedFile.fromJson(_printed(_invoiceFile, pages: 3));
      expect(f.fileName, _invoiceFile);
      expect(f.pages, 3);
      expect(f.contentType, 'application/pdf');
      expect(f.bytes, _pdf);
      expect(f.isPdf, isTrue);
      final html = PrintedFile.fromJson({
        ..._printed('x.pdf'),
        'base64': base64Encode(utf8.encode('<html>')),
      });
      expect(html.isPdf, isFalse);
      expect(
        () => PrintedFile.fromJson({..._printed('x.pdf'), 'base64': '%%%'}),
        throwsA(isA<FormatException>()),
      );
      expect(
        () => PrintedFile.fromJson({'fileName': 'x.pdf'}),
        throwsA(isA<FormatException>()),
      );
    });

    test(
      'LedgerApi sends print.form.list, print.document and print.report',
      () async {
        final rpc = _rpc()
          ..on(
            'print.form.list',
            (p) => p.containsKey('document') ? _invoiceForms : _reportForms,
          );
        final api = LedgerApi(rpc);

        final docForms = await api.printForms(docId: invoiceId);
        expect(rpc.lastParams('print.form.list'), {'document': invoiceId});
        expect(docForms.map((f) => f.code), [
          'trade.sales_waybill',
          'generic_document',
        ]);
        final reportForms = await api.printForms(report: 'trial_balance');
        expect(rpc.lastParams('print.form.list'), {'report': 'trial_balance'});
        expect(reportForms.single.code, 'generic_report');

        final doc = await api.printDocument(invoiceId);
        expect(rpc.lastParams('print.document'), {'id': invoiceId});
        expect(doc.fileName, _invoiceFile);
        await api.printDocument(invoiceId, form: 'generic_document');
        expect(rpc.lastParams('print.document'), {
          'id': invoiceId,
          'form': 'generic_document',
        });

        await api.printReport('trial_balance', {
          'org': orgId,
          'from': '2026-03-01',
        });
        expect(rpc.lastParams('print.report'), {
          'code': 'trial_balance',
          'params': {'org': orgId, 'from': '2026-03-01'},
        });
      },
    );

    test('ReportPrint drops display-only parameter keys', () {
      final t = ReportPrint('trial_balance', {
        'org': orgId,
        r'org$': 'ТОВ «Приклад Трейд»',
        'account': '281',
        r'account$': '281 Товари на складі',
      });
      expect(t.params, {'org': orgId, 'account': '281'});
      expect(t.form, isNull);
    });

    test('safePdfFileName keeps Cyrillic and makes a valid file name', () {
      expect(safePdfFileName(_invoiceFile), _invoiceFile);
      expect(
        safePdfFileName('Акт звірки 01/03/2026: ТОВ "Альфа"'),
        'Акт звірки 01_03_2026_ ТОВ _Альфа_.pdf',
      );
      expect(safePdfFileName('../../etc/passwd'), '_.._etc_passwd.pdf');
      expect(safePdfFileName('  '), 'Друкована форма.pdf');
      expect(safePdfFileName('.pdf'), 'Друкована форма.pdf');
      expect(safePdfFileName('Звіт.PDF'), 'Звіт.PDF');
    });

    test('pagesLabel declines «сторінка»', () {
      expect(pagesLabel(1), '1 сторінка');
      expect(pagesLabel(2), '2 сторінки');
      expect(pagesLabel(4), '4 сторінки');
      expect(pagesLabel(5), '5 сторінок');
      expect(pagesLabel(11), '11 сторінок');
      expect(pagesLabel(12), '12 сторінок');
      expect(pagesLabel(21), '21 сторінка');
      expect(pagesLabel(22), '22 сторінки');
      expect(pagesLabel(111), '111 сторінок');
    });
  });

  group('openers', () {
    test('web: the PDF comes over RPC and opens as a blob: tab', () async {
      final rpc = _rpc();
      final browser = _Browser();
      final opener = BlobPdfOpener(api: LedgerApi(rpc), browser: browser);
      final opened = await opener.openSavable(
        const DocumentPrint(invoiceId, form: 'trade.sales_waybill'),
      );
      // The session's token on the RPC call; no print ticket.
      expect(rpc.lastParams('print.document'), {
        'id': invoiceId,
        'form': 'trade.sales_waybill',
      });
      expect(rpc.count('auth.printTicket.get'), 0);
      expect(browser.tabs, ['blob:http://127.0.0.1:8080/1']);
      expect(browser.urls.values.single, _pdf);
      expect(opened.fileName, _invoiceFile);
      expect(
        opened.message,
        'Відкрито «$_invoiceFile» (1 сторінка) у новій вкладці. Зберегти '
        'файл під цим іменем — «Зберегти PDF»',
      );
      // After the tab opens, «Зберегти PDF» saves the same blob under the
      // server's file name.
      expect(
        opened.save(),
        'Збережено «$_invoiceFile» (1 сторінка) у завантаження браузера',
      );
      expect(browser.downloads, [
        ('blob:http://127.0.0.1:8080/1', _invoiceFile),
      ]);
      expect(rpc.count('print.document'), 1);
    });

    test('web: «Зберегти PDF» names the file as the desktop client', () async {
      const unsafe = 'Акт звірки 01/03/2026: ТОВ "Альфа".pdf';
      final rpc = _rpc()..onValue('print.report', _printed(unsafe, pages: 2));
      final browser = _Browser();
      final message = await BlobPdfOpener(
        api: LedgerApi(rpc),
        browser: browser,
      ).save(ReportPrint('trade.reconciliation_act', {'org': orgId}));
      expect(browser.tabs, isEmpty);
      expect(browser.downloads.single.$2, safePdfFileName(unsafe));
      expect(
        browser.downloads.single.$2,
        'Акт звірки 01_03_2026_ ТОВ _Альфа_.pdf',
      );
      expect(
        message,
        'Збережено «Акт звірки 01_03_2026_ ТОВ _Альфа_.pdf» (2 сторінки) у '
        'завантаження браузера',
      );
      expect(rpc.lastParams('print.report'), {
        'code': 'trade.reconciliation_act',
        'params': {'org': orgId},
      });
    });

    test('web: catalog items print over RPC too', () async {
      final rpc = _rpc()
        ..on('print.catalogItem', (p) => _printed('Особова картка П-2.pdf'));
      final browser = _Browser();
      await BlobPdfOpener(
        api: LedgerApi(rpc),
        browser: browser,
      ).open(const CatalogPrint('employees', 'e1', form: 'p2'));
      expect(rpc.lastParams('print.catalogItem'), {
        'type': 'employees',
        'id': 'e1',
        'form': 'p2',
      });
      expect(browser.tabs, hasLength(1));
    });

    test('web: a blocked tab can be opened again or saved', () async {
      final browser = _Browser()..allowTabs = false;
      final opener = BlobPdfOpener(api: LedgerApi(_rpc()), browser: browser);
      final blocked = await opener
          .open(ReportPrint('trial_balance', {'org': orgId}))
          .then<PdfPopupBlocked?>(
            (_) => null,
            onError: (Object e) => e as PdfPopupBlocked,
          );
      expect(blocked, isNotNull);
      expect(blocked!.uri.scheme, 'blob');
      browser.allowTabs = true;
      expect(blocked.retry(), isTrue);
      expect(browser.tabs, hasLength(2));
      expect(browser.tabs.toSet(), hasLength(1));
      expect(blocked.save!(), contains('Оборотно-сальдова відомість'));
      expect(browser.downloads.single.$1, browser.tabs.first);
    });

    test('web: only the addresses of the last forms are kept', () async {
      final browser = _Browser();
      final opener = BlobPdfOpener(api: LedgerApi(_rpc()), browser: browser);
      for (var i = 0; i < BlobPdfOpener.keptUrls + 2; i++) {
        await opener.open(const DocumentPrint(invoiceId));
      }
      expect(browser.revoked, [
        'blob:http://127.0.0.1:8080/1',
        'blob:http://127.0.0.1:8080/2',
      ]);
    });

    test('web: a response that is not a PDF is refused', () async {
      final rpc = _rpc()
        ..onValue('print.document', {
          ..._printed(_invoiceFile),
          'base64': base64Encode(utf8.encode('{"error":1}')),
        });
      final browser = _Browser();
      await expectLater(
        BlobPdfOpener(
          api: LedgerApi(rpc),
          browser: browser,
        ).open(const DocumentPrint(invoiceId)),
        throwsA(isA<PdfOpenFailure>()),
      );
      expect(browser.urls, isEmpty);
      expect(browser.tabs, isEmpty);
    });

    test(
      'Safari on iOS: a blob: tab and «Зберегти PDF», as on a desktop',
      () async {
        final browser = _Browser();
        final opened = await BlobPdfOpener(
          api: LedgerApi(_rpc()),
          browser: browser,
          window: () => const AppWindow(device: AppDevice.ios),
        ).openSavable(const DocumentPrint(invoiceId));
        expect(browser.tabs, hasLength(1));
        expect(opened.saveLabel, 'Зберегти PDF');
        expect(opened.message, contains('у новій вкладці'));
      },
    );

    test('iOS app window: the system viewer; «Поділитися» hands the file '
        'over, no download', () async {
      final browser = _Browser()..shareSupported = true;
      final opened = await BlobPdfOpener(
        api: LedgerApi(_rpc()),
        browser: browser,
        window: () => _iosApp,
      ).openSavable(const DocumentPrint(invoiceId));
      expect(browser.tabs, ['blob:http://127.0.0.1:8080/1']);
      expect(
        opened.message,
        'Відкрито «$_invoiceFile» (1 сторінка). Надрукувати, зберегти у '
        '«Файли» чи надіслати — кнопка «Поділитися» переглядача, '
        'повернутися — «Готово»',
      );
      expect(opened.saveLabel, 'Поділитися');
      expect(opened.save(), 'Відкрито «Поділитися» для «$_invoiceFile»');
      expect(browser.shares, [(_invoiceFile, 'application/pdf')]);
      expect(browser.downloads, isEmpty);
    });

    test('iOS app window without Web Share with files: no action after the '
        'viewer', () async {
      final opened = await BlobPdfOpener(
        api: LedgerApi(_rpc()),
        browser: _Browser(),
        window: () => _iosApp,
      ).openSavable(const DocumentPrint(invoiceId));
      expect(opened.saveLabel, isNull);
    });

    test('iOS app window: a viewer that wants a tap is opened by «Відкрити», '
        'not by pop-up settings', () async {
      final browser = _Browser()
        ..allowTabs = false
        ..shareSupported = true;
      final blocked =
          await BlobPdfOpener(
                api: LedgerApi(_rpc()),
                browser: browser,
                window: () => _iosApp,
              )
              .open(const DocumentPrint(invoiceId))
              .then<PdfPopupBlocked?>(
                (_) => null,
                onError: (Object e) => e as PdfPopupBlocked,
              );
      expect(
        blocked!.message,
        'Друкована форма «$_invoiceFile» готова — натисніть «Відкрити», щоб '
        'переглянути, надрукувати чи надіслати її',
      );
      expect(blocked.saveLabel, 'Поділитися');
      browser.allowTabs = true;
      expect(blocked.retry(), isTrue);
      blocked.save!();
      expect(browser.shares, hasLength(1));
      expect(browser.downloads, isEmpty);
    });

    test('iOS app window: «Зберегти PDF» goes to «Поділитися»; when it wants '
        'a tap, «Відкрити» shows the viewer', () async {
      final browser = _Browser()..shareSupported = true;
      final opener = BlobPdfOpener(
        api: LedgerApi(_rpc()),
        browser: browser,
        window: () => _iosApp,
      );
      expect(
        await opener.save(const DocumentPrint(invoiceId)),
        'PDF «$_invoiceFile» (1 сторінка) передано в «Поділитися»',
      );
      browser.shareOutcome = ShareOutcome.cancelled;
      expect(
        await opener.save(const DocumentPrint(invoiceId)),
        'PDF «$_invoiceFile» не збережено: «Поділитися» закрито',
      );
      browser.shareOutcome = ShareOutcome.needsTap;
      final blocked = await opener
          .save(const DocumentPrint(invoiceId))
          .then<PdfPopupBlocked?>(
            (_) => null,
            onError: (Object e) => e as PdfPopupBlocked,
          );
      expect(
        blocked!.message,
        'PDF «$_invoiceFile» готовий — натисніть «Відкрити» і збережіть його '
        'кнопкою «Поділитися» переглядача',
      );
      expect(browser.tabs, isEmpty);
      expect(blocked.retry(), isTrue);
      expect(browser.tabs, hasLength(1));
      expect(browser.downloads, isEmpty);
    });

    test('Android: the PDF is downloaded under its name, no empty tab; the '
        'message says where it is', () async {
      final browser = _Browser()..shareSupported = true;
      final opener = BlobPdfOpener(
        api: LedgerApi(_rpc()),
        browser: browser,
        window: () => _android,
      );
      final opened = await opener.openSavable(const DocumentPrint(invoiceId));
      expect(browser.tabs, isEmpty);
      expect(browser.downloads, [
        ('blob:http://127.0.0.1:8080/1', _invoiceFile),
      ]);
      expect(
        opened.message,
        'PDF «$_invoiceFile» (1 сторінка) збережено в «Завантаження» '
        'пристрою — відкрийте його з повідомлення браузера або з програми '
        '«Файли»',
      );
      expect(opened.saveLabel, 'Поділитися');
      opened.save();
      expect(browser.shares, [(_invoiceFile, 'application/pdf')]);
      expect(await opener.save(const DocumentPrint(invoiceId)), opened.message);
      expect(browser.downloads, hasLength(2));
    });

    test('Android without Web Share with files: no action', () async {
      final opened = await BlobPdfOpener(
        api: LedgerApi(_rpc()),
        browser: _Browser(),
        window: () =>
            const AppWindow(device: AppDevice.android, standalone: true),
      ).openSavable(const DocumentPrint(invoiceId));
      expect(opened.saveLabel, isNull);
    });

    test('desktop: the PDF is saved under its name and opened', () async {
      final rpc = _rpc();
      final desktop = _Desktop();
      final message = await desktop
          .opener(LedgerApi(rpc))
          .open(const DocumentPrint(invoiceId));
      expect(rpc.lastParams('print.document'), {'id': invoiceId});
      expect(desktop.written.keys, [_invoiceFile]);
      expect(desktop.written[_invoiceFile], _pdf);
      expect(desktop.launched, ['virno-print/$_invoiceFile']);
      expect(message, 'Відкрито «$_invoiceFile» (1 сторінка)');
    });

    test('desktop: without a PDF viewer the path is reported', () async {
      final desktop = _Desktop()..viewerWorks = false;
      final message = await desktop
          .opener(LedgerApi(_rpc()))
          .open(ReportPrint('trial_balance', {'org': orgId}));
      expect(
        message,
        startsWith(
          'PDF збережено: virno-print/Оборотно-сальдова відомість '
          '01.03.2026–31.03.2026.pdf (1 сторінка).',
        ),
      );
    });

    test('desktop: a response that is not a PDF is refused', () async {
      final rpc = _rpc()
        ..onValue('print.document', {
          ..._printed(_invoiceFile),
          'base64': base64Encode(utf8.encode('{"error":1}')),
        });
      final desktop = _Desktop();
      await expectLater(
        desktop.opener(LedgerApi(rpc)).open(const DocumentPrint(invoiceId)),
        throwsA(isA<PdfOpenFailure>()),
      );
      expect(desktop.written, isEmpty);
      expect(desktop.launched, isEmpty);
    });

    test(
      'desktop: writeTempPdf writes into the temp folder of the run',
      () async {
        final path = await writeTempPdf('Тест друку.pdf', _pdf);
        addTearDown(() => File(path).parent.deleteSync(recursive: true));
        expect(
          path,
          startsWith(
            '${Directory.systemTemp.path}${Platform.pathSeparator}virno-print-',
          ),
        );
        expect(path, endsWith('${Platform.pathSeparator}Тест друку.pdf'));
        expect(File(path).readAsBytesSync(), _pdf);
        // Printing again replaces the file.
        await writeTempPdf(
          'Тест друку.pdf',
          Uint8List.fromList([..._pdf, 0x0A]),
        );
        expect(File(path).lengthSync(), _pdf.length + 1);
      },
    );
  });

  group('document form', () {
    testWidgets('«Друк» prints the default form of a saved document', (
      tester,
    ) async {
      final rpc = _rpc();
      final desktop = _Desktop();
      final app = await _pump(
        tester,
        rpc,
        desktop,
        location: '/documents/$invoiceId',
      );
      final print = app.documentForm.printButtonByKey(const Key('doc-print'));
      expect(print.defaultButton, isShown);
      await print.defaultButton.tap();
      expect(rpc.lastParams('print.document'), {'id': invoiceId});
      expect(rpc.count('doc.save'), 0);
      expect(desktop.launched, ['virno-print/$_invoiceFile']);
      expect(
        app.screen.snack,
        showsText('Відкрито «$_invoiceFile» (1 сторінка)'),
      );
    });

    testWidgets('the arrow lists all forms; the chosen one is printed', (
      tester,
    ) async {
      final rpc = _rpc();
      final desktop = _Desktop();
      final app = await _pump(
        tester,
        rpc,
        desktop,
        location: '/documents/$invoiceId',
      );
      final print = app.documentForm.printButtonByKey(const Key('doc-print'));
      final menu = await print.openMenu();
      expect(menu, showsText('Видаткова накладна'));
      expect(menu, showsText('Документ (загальна форма)'));
      // The default form shows its shortcut.
      expect(menu, showsText('Ctrl+P'));
      await print.form('generic_document').tap();
      expect(rpc.lastParams('print.document'), {
        'id': invoiceId,
        'form': 'generic_document',
      });
      expect(desktop.written.keys, [
        'Реалізація товарів і послуг РН-000012 від 15.03.2026.pdf',
      ]);
    });

    // A multilingual form is listed in its default language (from
    // the contract or the counterparty) and once more in each other one; the
    // chosen entry sends its language
    testWidgets('a multilingual form is offered in each of its languages', (
      tester,
    ) async {
      const languages = [
        {'value': 'UK', 'label': 'Українська'},
        {'value': 'UK_EN', 'label': 'Українська + English'},
        {'value': 'EN', 'label': 'English (додатковий примірник)'},
      ];
      final rpc = _rpc()
        ..onValue('print.form.list', [
          {
            'code': 'trade.services_act',
            'label': 'Акт надання послуг (виконаних робіт)',
            'default': true,
            'languages': languages,
            'language': 'UK_EN',
          },
          _invoiceForms[1],
        ]);
      final desktop = _Desktop();
      final app = await _pump(
        tester,
        rpc,
        desktop,
        location: '/documents/$invoiceId',
      );
      final print = app.documentForm.printButtonByKey(const Key('doc-print'));
      final menu = await print.openMenu();
      expect(
        menu,
        showsText(
          'Акт надання послуг (виконаних робіт) — Українська + English',
        ),
      );
      expect(
        menu,
        showsText('Акт надання послуг (виконаних робіт) — Українська'),
      );
      expect(
        menu,
        showsText(
          'Акт надання послуг (виконаних робіт) — English (додатковий примірник)',
        ),
      );
      expect(print.formIn('trade.services_act', 'UK_EN'), isNot(isShown));
      await print.formIn('trade.services_act', 'EN').tap();
      expect(rpc.lastParams('print.document'), {
        'id': invoiceId,
        'form': 'trade.services_act',
        'language': 'EN',
      });
      // The default entry carries the default language of the document.
      await print.openMenu();
      await print.form('trade.services_act').tap();
      expect(rpc.lastParams('print.document'), {
        'id': invoiceId,
        'form': 'trade.services_act',
        'language': 'UK_EN',
      });
      // «Друк» leaves the choice of language to the server.
      await print.defaultButton.tap();
      expect(rpc.lastParams('print.document'), {'id': invoiceId});
    });

    testWidgets('Ctrl+P prints a clean document without asking', (
      tester,
    ) async {
      final rpc = _rpc(status: 'DRAFT');
      final desktop = _Desktop();
      final app = await _pump(
        tester,
        rpc,
        desktop,
        location: '/documents/$invoiceId',
      );
      await app.screen.keys.printForm();
      expect(app.screen.saveBeforePrintDialog, isNotShown);
      expect(rpc.lastParams('print.document'), {'id': invoiceId});
      expect(desktop.launched, hasLength(1));
    });

    testWidgets('a changed document: cancel, print the saved version, or '
        'save and print', (tester) async {
      final rpc = _rpc(status: 'DRAFT');
      final desktop = _Desktop();
      final app = await _pump(
        tester,
        rpc,
        desktop,
        location: '/documents/$invoiceId',
      );
      final form = app.documentForm;
      await form.comment.enterText('Друк після зміни');

      await form.keys.printForm();
      final dialog = app.screen.saveBeforePrintDialog;
      expect(dialog.title, 'Записати зміни перед друком?');
      await dialog.cancel();
      expect(rpc.count('print.document'), 0);
      expect(rpc.count('doc.save'), 0);

      await form.keys.printForm();
      await app.screen.saveBeforePrintDialog.printSaved();
      expect(rpc.count('print.document'), 1);
      expect(rpc.count('doc.save'), 0);
      // The edit is still there, unsaved.
      expect(app.screen, showsText('Реалізація товарів і послуг *'));

      await form.printButtonByKey(const Key('doc-print')).defaultButton.tap();
      await app.screen.saveBeforePrintDialog.saveAndPrint();
      expect(rpc.count('doc.save'), 1);
      expect(
        asJsonMap(rpc.lastParams('doc.save')['doc'])['comment'],
        'Друк після зміни',
      );
      expect(rpc.lastParams('doc.save')['post'], isFalse);
      expect(rpc.count('print.document'), 2);
      final order = [
        for (final c in rpc.calls)
          if (c.method == 'doc.save' || c.method == 'print.document') c.method,
      ];
      expect(order, ['print.document', 'doc.save', 'print.document']);
      expect(app.screen, hidesText('Реалізація товарів і послуг *'));
    });

    testWidgets('saving a changed posted document before print warns about '
        'reposting', (tester) async {
      final rpc = _rpc();
      final app = await _pump(
        tester,
        rpc,
        _Desktop(),
        location: '/documents/$invoiceId',
      );
      await app.documentForm.comment.enterText('X');
      await app.screen.keys.printForm();
      final dialog = app.screen.saveBeforePrintDialog;
      expect(
        app.screen,
        showsTextContaining('проведений документ буде перепроведено'),
      );
      await dialog.saveAndPrint();
      expect(rpc.lastParams('doc.save')['post'], isTrue);
      expect(rpc.count('print.document'), 1);
    });

    testWidgets('a new document is saved first, then printed', (tester) async {
      final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
      final desktop = _Desktop();
      final app = await _pump(
        tester,
        rpc,
        desktop,
        location: '/documents/new/trade.sales_invoice',
      );
      await app.screen.keys.printForm();
      final dialog = app.screen.saveBeforePrintDialog;
      expect(dialog.title, 'Записати документ перед друком?');
      // Only the saved document can be printed.
      expect(dialog.printSavedButton, isNotShown);
      await dialog.saveAndPrint();
      expect(rpc.count('doc.save'), 1);
      expect(rpc.lastParams('print.document'), {'id': draftId});
      expect(desktop.written.keys, [
        'Видаткова накладна РН-000013 від 15.03.2026.pdf',
      ]);
      expect(app.location, '/documents/$draftId');
      expect(
        app.screen.snack,
        showsText(
          'Відкрито «Видаткова накладна РН-000013 від 15.03.2026.pdf» '
          '(1 сторінка)',
        ),
      );
    });

    testWidgets('a failed save does not print', (tester) async {
      final rpc = _rpc()
        ..onValue('doc.new', invoiceJson(id: null))
        ..onError(
          'doc.save',
          const RpcException(
            code: RpcErrorCode.validation,
            message: 'Документ містить помилки',
          ),
        );
      final app = await _pump(
        tester,
        rpc,
        _Desktop(),
        location: '/documents/new/trade.sales_invoice',
      );
      await app.screen.keys.printForm();
      await app.screen.saveBeforePrintDialog.saveAndPrint();
      expect(rpc.count('doc.save'), 1);
      expect(rpc.count('print.document'), 0);
    });

    testWidgets('a server error is shown in a snack bar', (tester) async {
      final rpc = _rpc()
        ..onError(
          'print.document',
          const RpcException(
            code: RpcErrorCode.internalError,
            message: 'Не вдалося сформувати друковану форму',
          ),
        );
      final desktop = _Desktop();
      final app = await _pump(
        tester,
        rpc,
        desktop,
        location: '/documents/$invoiceId',
      );
      await app.screen.keys.printForm();
      expect(
        app.screen.snack,
        showsText('Не вдалося сформувати друковану форму'),
      );
      expect(desktop.launched, isEmpty);
      // The button is usable again.
      expect(
        app.documentForm
            .printButtonByKey(const Key('doc-print'))
            .defaultButton
            .isEnabled,
        isTrue,
      );
    });

    testWidgets('web: a blocked tab offers «Відкрити»', (tester) async {
      final browser = _Browser()..allowTabs = false;
      final rpc = _rpc();
      final app = await _pumpWeb(
        tester,
        rpc,
        browser,
        location: '/documents/$invoiceId',
      );
      await app.screen.keys.printForm();
      final snack = app.screen.snack;
      expect(snack, showsTextContaining('Браузер заблокував'));
      expect(snack.actionLabel, 'Відкрити');
      browser.allowTabs = true;
      await snack.tapAction();
      expect(browser.tabs, [
        'blob:http://127.0.0.1:8080/1',
        'blob:http://127.0.0.1:8080/1',
      ]);
      expect(rpc.count('print.document'), 1);
    });

    testWidgets('web: blocked again — the snack bar offers «Зберегти PDF»', (
      tester,
    ) async {
      final browser = _Browser()..allowTabs = false;
      final app = await _pumpWeb(
        tester,
        _rpc(),
        browser,
        location: '/documents/$invoiceId',
      );
      await app.screen.keys.printForm();
      await app.screen.snack.tapAction();
      final snack = app.screen.snack;
      expect(snack, showsTextContaining('знову заблокував'));
      expect(snack.actionLabel, 'Зберегти PDF');
      await snack.tapAction();
      expect(browser.downloads.single.$2, _invoiceFile);
      expect(
        app.screen.snack,
        showsTextContaining('Збережено «$_invoiceFile»'),
      );
    });

    testWidgets('web: Ctrl+P opens a blob: tab without a print ticket, '
        'the snack bar saves the PDF under its name', (tester) async {
      final browser = _Browser();
      final rpc = _rpc();
      final app = await _pumpWeb(
        tester,
        rpc,
        browser,
        location: '/documents/$invoiceId',
      );
      await app.screen.keys.printForm();
      expect(rpc.lastParams('print.document'), {'id': invoiceId});
      expect(rpc.count('auth.printTicket.get'), 0);
      expect(browser.tabs, ['blob:http://127.0.0.1:8080/1']);
      final snack = app.screen.snack;
      expect(snack, showsTextContaining('Відкрито «$_invoiceFile»'));
      expect(snack.actionLabel, 'Зберегти PDF');
      await snack.tapAction();
      expect(browser.downloads, [
        ('blob:http://127.0.0.1:8080/1', _invoiceFile),
      ]);
      expect(
        app.screen.snack,
        showsText(
          'Збережено «$_invoiceFile» (1 сторінка) у завантаження браузера',
        ),
      );
    });

    testWidgets('web: «Зберегти PDF» of the print menu saves the default form '
        'without a tab', (tester) async {
      final browser = _Browser();
      final rpc = _rpc();
      final app = await _pumpWeb(
        tester,
        rpc,
        browser,
        location: '/documents/$invoiceId',
      );
      final print = app.documentForm.printButtonByKey(const Key('doc-print'));
      await print.openMenu();
      expect(
        print.saveItem.label,
        'Зберегти PDF: Видаткова накладна Ctrl+Alt+P',
      );
      await print.saveItem.tap();
      expect(rpc.lastParams('print.document'), {'id': invoiceId});
      expect(browser.tabs, isEmpty);
      expect(browser.downloads.single.$2, _invoiceFile);
      expect(
        app.screen.snack,
        showsTextContaining('Збережено «$_invoiceFile»'),
      );
      // The next print opens a tab again.
      await app.screen.keys.printForm();
      expect(browser.tabs, hasLength(1));
      expect(browser.downloads, hasLength(1));
    });

    testWidgets('web: Ctrl+Alt+P saves the default form under its name '
        'without a tab; the menu shows the key', (tester) async {
      final browser = _Browser();
      final rpc = _rpc();
      final app = await _pumpWeb(
        tester,
        rpc,
        browser,
        location: '/documents/$invoiceId',
      );
      await app.screen.keys.savePdf();
      expect(rpc.lastParams('print.document'), {'id': invoiceId});
      expect(browser.tabs, isEmpty);
      expect(browser.downloads.single.$2, _invoiceFile);
      expect(
        app.screen.snack,
        showsTextContaining('Збережено «$_invoiceFile»'),
      );
      final print = app.documentForm.printButtonByKey(const Key('doc-print'));
      await print.openMenu();
      expect(print.saveItemKey, 'Ctrl+Alt+P');
      expect(AppCommands.hint(AppCommands.savePdf), 'Ctrl+Alt+P');
    });

    testWidgets('web: a finger has no Ctrl+Alt+P — the menu opened by a '
        'finger names no key, «Зберегти PDF» stays', (tester) async {
      final app = await _pumpWeb(
        tester,
        _rpc(),
        _Browser(),
        location: '/documents/$invoiceId',
      );
      final print = app.documentForm.printButtonByKey(const Key('doc-print'));
      await print.openMenuByFinger();
      expect(print.saveItem, isShown);
      expect(print.saveItemKey, isNull);
    });

    testWidgets('web: Ctrl+Alt+P on a changed document asks to save first, '
        'then saves the file', (tester) async {
      final browser = _Browser();
      final rpc = _rpc(status: 'DRAFT');
      final app = await _pumpWeb(
        tester,
        rpc,
        browser,
        location: '/documents/$invoiceId',
      );
      final form = app.documentForm;
      await form.comment.enterText('Змінено');
      await form.keys.savePdf();
      await app.screen.saveBeforePrintDialog.saveAndPrint();
      expect(rpc.count('doc.save'), 1);
      expect(browser.tabs, isEmpty);
      expect(browser.downloads.single.$2, _invoiceFile);
    });

    testWidgets('iOS app window: Ctrl+P opens the system viewer, the snack '
        'bar offers «Поділитися»', (tester) async {
      final browser = _Browser()..shareSupported = true;
      final app = await _pumpWeb(
        tester,
        _rpc(),
        browser,
        location: '/documents/$invoiceId',
        window: _iosApp,
      );
      await app.screen.keys.printForm();
      expect(browser.tabs, hasLength(1));
      final snack = app.screen.snack;
      expect(snack, showsTextContaining('кнопка «Поділитися» переглядача'));
      expect(snack.actionLabel, 'Поділитися');
      await snack.tapAction();
      expect(browser.shares, [(_invoiceFile, 'application/pdf')]);
      expect(browser.downloads, isEmpty);
    });

    testWidgets('iOS app window: a viewer that wants a tap — «Відкрити», then '
        '«Поділитися»', (tester) async {
      final browser = _Browser()
        ..allowTabs = false
        ..shareSupported = true;
      final app = await _pumpWeb(
        tester,
        _rpc(),
        browser,
        location: '/documents/$invoiceId',
        window: _iosApp,
      );
      await app.screen.keys.printForm();
      var snack = app.screen.snack;
      expect(snack, showsTextContaining('готова — натисніть «Відкрити»'));
      expect(snack.actionLabel, 'Відкрити');
      await snack.tapAction();
      snack = app.screen.snack;
      expect(snack, showsTextContaining('Переглядач не відкрився'));
      expect(snack.actionLabel, 'Поділитися');
      await snack.tapAction();
      expect(browser.shares, hasLength(1));
      expect(browser.downloads, isEmpty);
    });

    testWidgets('Android: Ctrl+P downloads the PDF and says where; the snack '
        'bar offers «Поділитися»', (tester) async {
      final browser = _Browser()..shareSupported = true;
      final app = await _pumpWeb(
        tester,
        _rpc(),
        browser,
        location: '/documents/$invoiceId',
        window: _android,
      );
      await app.screen.keys.printForm();
      expect(browser.tabs, isEmpty);
      expect(browser.downloads.single.$2, _invoiceFile);
      final snack = app.screen.snack;
      expect(snack, showsTextContaining('збережено в «Завантаження»'));
      expect(snack.actionLabel, 'Поділитися');
    });

    testWidgets('Android without Web Share with files: the message alone', (
      tester,
    ) async {
      final app = await _pumpWeb(
        tester,
        _rpc(),
        _Browser(),
        location: '/documents/$invoiceId',
        window: _android,
      );
      await app.screen.keys.printForm();
      expect(app.screen.snack.actionLabel, isNull);
    });

    testWidgets('desktop: Ctrl+Alt+P does nothing', (tester) async {
      final rpc = _rpc();
      final desktop = _Desktop();
      final app = await _pump(
        tester,
        rpc,
        desktop,
        location: '/documents/$invoiceId',
      );
      await app.screen.keys.savePdf();
      expect(rpc.count('print.document'), 0);
      expect(desktop.written, isEmpty);
      expect(app.screen.snack, isNotShown);
    });

    testWidgets('desktop: the print menu has no «Зберегти PDF»', (
      tester,
    ) async {
      final app = await _pump(
        tester,
        _rpc(),
        _Desktop(),
        location: '/documents/$invoiceId',
      );
      final print = app.documentForm.printButtonByKey(const Key('doc-print'));
      final menu = await print.openMenu();
      expect(menu.labels, isNot(contains(startsWith('Зберегти PDF'))));
    });

    testWidgets('a type without print forms has no print button', (
      tester,
    ) async {
      final rpc = _rpc()
        ..onValue('doc.get', {
          ...invoiceJson(),
          'id': paymentId,
          'type': 'cash.bank_receipt',
          'number': 'НБ-000004',
          'header': {'counterparty': alphaId, 'amount': '1440.00'},
          'tables': <String, Object?>{},
        });
      final app = await _pump(
        tester,
        rpc,
        _Desktop(),
        location: '/documents/$paymentId',
      );
      expect(app.screen.button(const Key('doc-print-default')), isNotShown);
      await app.screen.keys.printForm();
      expect(
        app.screen.snack,
        showsText(
          'Для документів виду «Надходження на банківський рахунок» немає друкованих '
          'форм',
        ),
      );
      expect(rpc.count('print.document'), 0);
    });
  });

  group('document journal', () {
    final rows = [
      {
        'id': invoiceId,
        'type': 'trade.sales_invoice',
        'typeLabel': 'Реалізація товарів і послуг',
        'number': 'РН-000012',
        'date': '2026-03-15',
        'status': 'POSTED',
        'total': '1440.00',
      },
      {
        'id': paymentId,
        'type': 'cash.bank_receipt',
        'typeLabel': 'Надходження на банківський рахунок',
        'number': 'НБ-000004',
        'date': '2026-03-20',
        'status': 'DRAFT',
        'total': '1440.00',
      },
    ];

    testWidgets('Ctrl+P prints the selected document', (tester) async {
      final rpc = _rpc()..on('doc.list', (_) => page(rows));
      final desktop = _Desktop();
      final app = await _pump(tester, rpc, desktop, location: '/documents');
      final print = app.journal.printButtonByKey(const Key('journal-print'));
      expect(print.defaultButton.isEnabled, isTrue);
      await app.screen.keys.printForm();
      expect(rpc.lastParams('print.document'), {'id': invoiceId});
      expect(desktop.written.keys, [_invoiceFile]);

      // The menu offers the forms of the selected document's type.
      await print.printForm('generic_document');
      expect(rpc.lastParams('print.document'), {
        'id': invoiceId,
        'form': 'generic_document',
      });

      // A type without forms: nothing is requested.
      await app.screen.keys.arrowDown();
      rpc.clearCalls();
      await app.screen.keys.printForm();
      expect(rpc.count('print.document'), 0);
      expect(print.defaultButton.isEnabled, isFalse);
    });

    testWidgets('web: Ctrl+Alt+P saves the selected document; a type '
        'without forms saves nothing', (tester) async {
      final rpc = _rpc()..on('doc.list', (_) => page(rows));
      final browser = _Browser();
      final app = await _pumpWeb(tester, rpc, browser, location: '/documents');
      await app.screen.keys.savePdf();
      expect(rpc.lastParams('print.document'), {'id': invoiceId});
      expect(browser.tabs, isEmpty);
      expect(browser.downloads.single.$2, _invoiceFile);

      await app.screen.keys.arrowDown();
      rpc.clearCalls();
      await app.screen.keys.savePdf();
      expect(rpc.count('print.document'), 0);
      expect(browser.downloads, hasLength(1));
    });

    testWidgets('desktop: Ctrl+Alt+P in the journal does nothing', (
      tester,
    ) async {
      final rpc = _rpc()..on('doc.list', (_) => page(rows));
      final desktop = _Desktop();
      final app = await _pump(tester, rpc, desktop, location: '/documents');
      await app.screen.keys.savePdf();
      expect(rpc.count('print.document'), 0);
      expect(desktop.written, isEmpty);
    });

    testWidgets('an empty journal has nothing to print', (tester) async {
      final rpc = _rpc()..on('doc.list', (_) => page(const []));
      final app = await _pump(tester, rpc, _Desktop(), location: '/documents');
      expect(
        app.journal
            .printButtonByKey(const Key('journal-print'))
            .defaultButton
            .isEnabled,
        isFalse,
      );
      await app.screen.keys.printForm();
      expect(rpc.count('print.document'), 0);
    });
  });

  group('report viewer', () {
    testWidgets('«PDF» prints the formed report with its parameters', (
      tester,
    ) async {
      final rpc = _rpc();
      final desktop = _Desktop();
      final app = await _pump(
        tester,
        rpc,
        desktop,
        location: '/reports/trial_balance?run=1',
      );
      final report = app.report;
      expect(report.button(const Key('action-exportCsv')), isShown);
      final pdf = report.printButtonByKey(const Key('report-pdf'));
      await pdf.defaultButton.tap();
      final sent = rpc.lastParams('print.report');
      expect(sent['code'], 'trial_balance');
      expect(sent.containsKey('form'), isFalse);
      final params = asJsonMap(sent['params']);
      expect(params, rpc.lastParams('report.run')['params']);
      expect(params['org'], orgId);
      expect(params.keys.where((k) => k.endsWith(r'$')), isEmpty);
      expect(desktop.written.keys, [
        'Оборотно-сальдова відомість 01.03.2026–31.03.2026.pdf',
      ]);

      final menu = await pdf.openMenu();
      expect(menu, showsText('Звіт (загальна форма)'));
      expect(menu, showsText('Друк таблиці з екрана…'));
      await pdf.form('generic_report').tap();
      expect(rpc.lastParams('print.report')['form'], 'generic_report');
    });

    testWidgets('Ctrl+P opens the PDF; nothing before the report is formed', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await _pump(
        tester,
        rpc,
        _Desktop(),
        location: '/reports/trial_balance',
      );
      await app.screen.keys.printForm();
      expect(rpc.count('print.report'), 0);
      await app.report.run();
      await app.screen.keys.printForm();
      expect(rpc.count('print.report'), 1);
      expect(
        app.screen.byKey(WidgetHarness.kind, const Key('print-page')),
        isNotShown,
      );
    });

    testWidgets('web: Ctrl+Alt+P saves the formed report; nothing before', (
      tester,
    ) async {
      final rpc = _rpc();
      final browser = _Browser();
      final app = await _pumpWeb(
        tester,
        rpc,
        browser,
        location: '/reports/trial_balance',
      );
      await app.screen.keys.savePdf();
      expect(rpc.count('print.report'), 0);
      await app.report.run();
      await app.screen.keys.savePdf();
      expect(rpc.count('print.report'), 1);
      expect(browser.tabs, isEmpty);
      expect(
        browser.downloads.single.$2,
        'Оборотно-сальдова відомість 01.03.2026–31.03.2026.pdf',
      );
    });

    testWidgets('desktop: Ctrl+Alt+P in a report does nothing', (tester) async {
      final rpc = _rpc();
      final desktop = _Desktop();
      final app = await _pump(
        tester,
        rpc,
        desktop,
        location: '/reports/trial_balance?run=1',
      );
      await app.screen.keys.savePdf();
      expect(rpc.count('print.report'), 0);
      expect(desktop.written, isEmpty);
    });
  });

  group('catalog item card', () {
    FakeRpc catalogRpc() => _rpc()
      ..onValue('ui.prefs.get', const <String, Object?>{})
      ..on('ui.prefs.set', (_) => null)
      ..on(
        'choice.links.calculate',
        (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
      )
      ..on(
        'catalog.get',
        (p) => counterparties.firstWhere((c) => c['id'] == p['id']),
      )
      ..on(
        'print.form.list',
        (p) => p['catalogType'] == 'counterparty'
            ? [
                {
                  'code': 'counterparty_card',
                  'label': 'Картка контрагента',
                  'default': true,
                },
              ]
            : <Object>[],
      )
      ..onValue('print.catalogItem', _printed('Картка контрагента.pdf'));

    testWidgets('web: Ctrl+Alt+P saves the card under its name', (
      tester,
    ) async {
      final rpc = catalogRpc();
      final browser = _Browser();
      final app = await _pumpWeb(
        tester,
        rpc,
        browser,
        location: AppRoutes.catalog('counterparty'),
      );
      unawaited(
        app.router.push(AppRoutes.catalogItem('counterparty', alphaId)),
      );
      await tester.pumpAndSettle();
      await app.catalogItem.keys.savePdf();
      expect(rpc.lastParams('print.catalogItem'), {
        'type': 'counterparty',
        'id': alphaId,
      });
      expect(browser.tabs, isEmpty);
      expect(browser.downloads.single.$2, 'Картка контрагента.pdf');
    });

    testWidgets('desktop: Ctrl+Alt+P on the card does nothing', (tester) async {
      final rpc = catalogRpc();
      final desktop = _Desktop();
      final app = await _pump(
        tester,
        rpc,
        desktop,
        location: AppRoutes.catalog('counterparty'),
      );
      unawaited(
        app.router.push(AppRoutes.catalogItem('counterparty', alphaId)),
      );
      await tester.pumpAndSettle();
      expect(app.catalogItem.printButton, isShown);
      await app.catalogItem.keys.savePdf();
      expect(rpc.count('print.catalogItem'), 0);
      expect(desktop.written, isEmpty);
    });
  });
}
