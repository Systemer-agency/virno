import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/pwa/app_window.dart';

// What each window can do with a PDF, a printout and a file. The web probe
// reads the browser; these are the facts printing and saving files decide by.
void main() {
  const desktopApp = AppWindow(device: AppDevice.desktop, standalone: true);
  const iosTab = AppWindow(device: AppDevice.ios);
  const iosApp = AppWindow(device: AppDevice.ios, standalone: true);
  const androidTab = AppWindow(device: AppDevice.android);
  const androidApp = AppWindow(device: AppDevice.android, standalone: true);

  test('the native build is a desktop program', () {
    expect(probeAppWindow(), AppWindow.desktopTab);
  });

  test('a desktop tab and a desktop app window print, download and show a '
      'PDF in a tab and in a frame', () {
    for (final w in [AppWindow.desktopTab, desktopApp]) {
      expect(w.printDialog, isTrue, reason: '$w');
      expect(w.downloads, isTrue, reason: '$w');
      expect(w.pdfTab, isTrue, reason: '$w');
      expect(w.pdfFrame, isTrue, reason: '$w');
      expect(w.iosApp, isFalse, reason: '$w');
    }
  });

  test('Safari on iOS prints and downloads, shows a PDF in a tab, not in a '
      'frame', () {
    expect(iosTab.printDialog, isTrue);
    expect(iosTab.downloads, isTrue);
    expect(iosTab.pdfTab, isTrue);
    expect(iosTab.pdfFrame, isFalse);
    expect(iosTab.iosApp, isFalse);
  });

  test('an iOS app window has no print dialog and no downloads; a PDF goes '
      'to the system viewer', () {
    expect(iosApp.iosApp, isTrue);
    expect(iosApp.printDialog, isFalse);
    expect(iosApp.downloads, isFalse);
    expect(iosApp.pdfTab, isTrue);
    expect(iosApp.pdfFrame, isFalse);
  });

  test('Android, in a tab and as an app, downloads a PDF instead of a tab', () {
    for (final w in [androidTab, androidApp]) {
      expect(w.printDialog, isTrue, reason: '$w');
      expect(w.downloads, isTrue, reason: '$w');
      expect(w.pdfTab, isFalse, reason: '$w');
      expect(w.pdfFrame, isFalse, reason: '$w');
      expect(w.iosApp, isFalse, reason: '$w');
    }
  });

  test('windows compare by value', () {
    expect(const AppWindow(device: AppDevice.ios, standalone: true), iosApp);
    expect(iosApp, isNot(iosTab));
    expect(iosApp.hashCode, iosApp.hashCode);
    expect('$iosApp', 'AppWindow(ios, standalone)');
  });
}
