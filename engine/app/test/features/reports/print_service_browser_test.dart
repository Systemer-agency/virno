import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/pwa/app_window.dart';
import 'package:oblik/features/reports/print_service_browser.dart';

import '../../support/fake_file_browser.dart';

// A print-ready HTML of the web client in each window:
// «Друк таблиці з екрана…» of a report, the reconciliation printout of
// a regulated form.
void main() {
  const html = '<!DOCTYPE html><html><body>Оборотно-сальдова</body></html>';
  const iosApp = AppWindow(device: AppDevice.ios, standalone: true);
  const iosTab = AppWindow(device: AppDevice.ios);
  const android = AppWindow(device: AppDevice.android, standalone: true);
  const desktopApp = AppWindow(device: AppDevice.desktop, standalone: true);

  late FakeFileBrowser browser;
  late List<String> framed;

  BrowserHtmlPrinter printer(AppWindow window) => BrowserHtmlPrinter(
    browser: browser,
    window: () => window,
    frame: (h) async {
      framed.add(h);
      return 'Документ передано на друк';
    },
  );

  setUp(() {
    browser = FakeFileBrowser();
    framed = [];
  });

  group('a report as it is on screen', () {
    test('a window with a print dialog prints from the hidden frame, as '
        'before', () async {
      for (final w in [AppWindow.desktopTab, desktopApp, iosTab, android]) {
        framed.clear();
        expect(await printer(w).print(html), 'Документ передано на друк');
        expect(framed, [html], reason: '$w');
      }
      expect(browser.tabs, isEmpty);
      expect(browser.urls, isEmpty);
    });

    test('an iOS app window opens it in the system viewer: there '
        '«Поділитися» → «Друк» prints it', () async {
      final message = await printer(iosApp).print(html);
      expect(framed, isEmpty);
      expect(message, BrowserHtmlPrinter.viewerMessage);
      final url = browser.tabs.single;
      expect(utf8.decode(browser.urls[url]!), html);
      expect(browser.types[url], 'text/html;charset=utf-8');
    });

    test('an iOS app window that wants a tap offers «Відкрити»', () async {
      browser.allowTabs = false;
      final message = await printer(iosApp).print(html);
      expect(
        message,
        'Друкована форма готова — натисніть «Відкрити» у вікні внизу',
      );
      expect(browser.offers.single.title, 'Друкована форма готова');
      expect(browser.offerLabels, ['Відкрити']);
      browser
        ..allowTabs = true
        ..tapOffer('Відкрити');
      expect(browser.tabs, hasLength(2));
      expect(browser.tabs.toSet(), hasLength(1));
      expect(framed, isEmpty);
    });
  });

  group('the printout of a regulated form', () {
    test('a new tab, as before', () async {
      for (final w in [AppWindow.desktopTab, desktopApp, iosTab, android]) {
        final message = await printer(w).openPrintout(html);
        expect(
          message,
          // No key: an Android tab has no Ctrl+P.
          'Розшифровку показників для звірки відкрито в новій вкладці '
          'браузера — надрукуйте її командою «Друк» браузера',
          reason: '$w',
        );
      }
      expect(browser.tabs, hasLength(4));
      expect(framed, isEmpty);
    });

    test('a blocked tab prints from the hidden frame, as before', () async {
      browser.allowTabs = false;
      expect(
        await printer(AppWindow.desktopTab).openPrintout(html),
        'Документ передано на друк',
      );
      expect(framed, [html]);
    });

    test('an iOS app window: the system viewer, and a blocked one is not '
        'printed from a frame that prints nothing there', () async {
      expect(
        await printer(iosApp).openPrintout(html),
        BrowserHtmlPrinter.viewerMessage,
      );
      browser.allowTabs = false;
      await printer(iosApp).openPrintout(html);
      expect(framed, isEmpty);
      expect(browser.offerLabels, ['Відкрити']);
    });
  });
}
