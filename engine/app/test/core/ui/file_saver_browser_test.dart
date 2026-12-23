import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/file_saver_browser.dart';
import 'package:oblik/core/ui/pwa/app_window.dart';

import '../../support/fake_file_browser.dart';

// Files of the web client in each window: the export of a report, an XML file
// of the DPS, an attachment.
void main() {
  const xml = 'J0200125.xml';
  const xmlType = 'application/xml';
  final bytes = Uint8List.fromList(utf8.encode('<DECLAR/>'));

  const iosApp = AppWindow(device: AppDevice.ios, standalone: true);
  const iosTab = AppWindow(device: AppDevice.ios);
  const android = AppWindow(device: AppDevice.android, standalone: true);
  const desktopApp = AppWindow(device: AppDevice.desktop, standalone: true);

  BrowserFiles files(FakeFileBrowser browser, AppWindow window) =>
      BrowserFiles(browser: browser, window: () => window);

  group('save', () {
    test('a desktop tab, a desktop app window and Safari on iOS download the '
        'file under its name, as before', () async {
      for (final w in [AppWindow.desktopTab, desktopApp, iosTab]) {
        final browser = FakeFileBrowser()..shareSupported = true;
        final message = await files(browser, w).save(xml, bytes, xmlType);
        expect(message, 'Файл «$xml» передано браузеру для завантаження');
        expect(browser.downloads.single.$2, xml, reason: '$w');
        expect(browser.urls.values.single, bytes);
        expect(browser.types.values.single, xmlType);
        expect(browser.shares, isEmpty);
        expect(browser.tabs, isEmpty);
        expect(browser.offers, isEmpty);
      }
    });

    test('Android downloads it and says where the file is', () async {
      final browser = FakeFileBrowser();
      final message = await files(browser, android).save(xml, bytes, xmlType);
      expect(browser.downloads.single.$2, xml);
      expect(
        message,
        'Файл «$xml» збережено в «Завантаження» пристрою — відкрийте його з '
        'повідомлення браузера або з програми «Файли»',
      );
    });

    test('an iOS app window hands the file to «Поділитися» instead of a '
        'download', () async {
      final browser = FakeFileBrowser()..shareSupported = true;
      final message = await files(
        browser,
        iosApp,
      ).save('Звіт.csv', bytes, 'text/csv;charset=utf-8');
      expect(browser.downloads, isEmpty);
      // The media type without parameters, as «Поділитися» expects it.
      expect(browser.shares, [('Звіт.csv', 'text/csv')]);
      expect(browser.offers, isEmpty);
      expect(message, 'Файл «Звіт.csv» передано в «Поділитися»');
    });

    test('an iOS app window: «Поділитися» closed without a choice', () async {
      final browser = FakeFileBrowser()
        ..shareSupported = true
        ..shareOutcome = ShareOutcome.cancelled;
      final message = await files(browser, iosApp).save(xml, bytes, xmlType);
      expect(message, 'Файл «$xml» не збережено: «Поділитися» закрито');
      expect(browser.offers, isEmpty);
    });

    test('an iOS app window: the tap was spent on the request — a window '
        'offers «Поділитися…» and «Відкрити» for a second tap', () async {
      final browser = FakeFileBrowser()
        ..shareSupported = true
        ..shareOutcome = ShareOutcome.needsTap;
      final message = await files(browser, iosApp).save(xml, bytes, xmlType);
      expect(
        message,
        'Файл «$xml» готовий — виберіть у вікні внизу, що з ним зробити',
      );
      expect(browser.offers.single.title, 'Файл «$xml» готовий');
      expect(
        browser.offers.single.text,
        'Збережіть його у «Файли», надішліть чи надрукуйте.',
      );
      expect(browser.offerLabels, ['Поділитися…', 'Відкрити']);
      browser.tapOffer('Поділитися…');
      expect(browser.shares, hasLength(2));
      browser.tapOffer('Відкрити');
      expect(browser.tabs.single, browser.urls.keys.single);
      expect(browser.downloads, isEmpty);
    });

    test('an iOS app window without Web Share with files: the window offers '
        'the system viewer, whose «Поділитися» saves it', () async {
      final browser = FakeFileBrowser();
      await files(browser, iosApp).save(xml, bytes, xmlType);
      expect(browser.shares, isEmpty);
      expect(browser.offerLabels, ['Відкрити']);
      expect(
        browser.offers.single.text,
        'Відкрийте його й збережіть кнопкою «Поділитися» переглядача.',
      );
    });

    test('only the addresses of the last files are kept', () async {
      final browser = FakeFileBrowser();
      final saver = files(browser, AppWindow.desktopTab);
      for (var i = 0; i < 22; i++) {
        await saver.save(xml, bytes, xmlType);
      }
      expect(browser.revoked, [
        'blob:http://127.0.0.1:8080/1',
        'blob:http://127.0.0.1:8080/2',
      ]);
    });
  });

  group('open (an attachment)', () {
    final pdf = Uint8List.fromList(utf8.encode('%PDF-1.7\n'));

    test('a desktop browser opens a new tab, as before', () async {
      final browser = FakeFileBrowser();
      final message = await files(
        browser,
        AppWindow.desktopTab,
      ).open('Договір.pdf', pdf, 'application/pdf');
      expect(browser.tabs, hasLength(1));
      expect(message, 'Файл «Договір.pdf» відкрито в новій вкладці');
    });

    test('a desktop browser that blocked the tab says so, as before', () async {
      final browser = FakeFileBrowser()..allowTabs = false;
      final message = await files(
        browser,
        AppWindow.desktopTab,
      ).open('Договір.pdf', pdf, 'application/pdf');
      expect(
        message,
        'Браузер заблокував нову вкладку: дозвольте спливні вікна або '
        'збережіть файл',
      );
      expect(browser.offers, isEmpty);
    });

    test(
      'Android downloads a PDF and says where; a picture opens in a tab',
      () async {
        final browser = FakeFileBrowser();
        final saver = files(browser, android);
        final message = await saver.open('Договір.pdf', pdf, 'application/pdf');
        expect(browser.tabs, isEmpty);
        expect(browser.downloads.single.$2, 'Договір.pdf');
        expect(message, BrowserFiles.savedOnAndroid('Договір.pdf'));
        await saver.open('Чек.png', pdf, 'image/png');
        expect(browser.tabs, hasLength(1));
      },
    );

    test('an iOS app window opens the system viewer', () async {
      final browser = FakeFileBrowser();
      final message = await files(
        browser,
        iosApp,
      ).open('Договір.pdf', pdf, 'application/pdf');
      expect(browser.tabs, hasLength(1));
      expect(
        message,
        'Файл «Договір.pdf» відкрито в переглядачі. Зберегти чи надіслати — '
        '«Поділитися», повернутися — «Готово»',
      );
    });

    test('an iOS app window that wants a tap offers «Відкрити» and '
        '«Поділитися…»', () async {
      final browser = FakeFileBrowser()
        ..allowTabs = false
        ..shareSupported = true;
      final message = await files(
        browser,
        iosApp,
      ).open('Договір.pdf', pdf, 'application/pdf');
      expect(
        message,
        'Файл «Договір.pdf» готовий — натисніть «Відкрити» у вікні внизу',
      );
      expect(browser.offerLabels, ['Відкрити', 'Поділитися…']);
      browser
        ..allowTabs = true
        ..tapOffer('Відкрити');
      expect(browser.tabs, hasLength(2));
      expect(browser.tabs.toSet(), hasLength(1));
      browser.tapOffer('Поділитися…');
      expect(browser.shares, [('Договір.pdf', 'application/pdf')]);
    });
  });
}
