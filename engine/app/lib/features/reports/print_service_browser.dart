import 'dart:convert';
import 'dart:typed_data';

import '../../core/ui/file_saver_browser.dart';
import '../../core/ui/pwa/app_window.dart';

/// Sends the web client's print-ready HTML (a report as it is on screen, the
/// reconciliation printout of a regulated form) to wherever this window can
/// print it ([AppWindow]):
///
/// - where `window.print()` shows the dialog: the hidden frame of the page
///   ([frame]) for a report, a new tab for a printout;
/// - an iOS app window, where `window.print()` does nothing: a `blob:` address
///   in the system viewer, printed through its «Поділитися» → «Друк»; if the
///   browser wants a tap for that, a [FileOffer] with «Відкрити».
final class BrowserHtmlPrinter {
  BrowserHtmlPrinter({
    required this.browser,
    required this.window,
    required this.frame,
  }) : _urls = BlobUrls(browser);

  final FileBrowser browser;
  final AppWindow Function() window;

  /// Prints the HTML from a hidden frame through the print dialog of the
  /// browser; returns the message.
  final Future<String> Function(String html) frame;

  final BlobUrls _urls;

  static const _type = 'text/html;charset=utf-8';

  String _url(String html) =>
      _urls.keep(Uint8List.fromList(utf8.encode(html)), _type);

  /// A report as it is on screen.
  Future<String> print(String html) async {
    if (window().printDialog) return frame(html);
    return _inViewer(_url(html));
  }

  /// Opens the reconciliation printout of a regulated form in a new tab rather
  /// than a print dialog that blocks the client; uses the hidden frame if the
  /// browser blocked the tab.
  Future<String> openPrintout(String html) async {
    final w = window();
    final url = _url(html);
    if (w.iosApp) return _inViewer(url);
    if (browser.openTab(url)) {
      // The message names no key, because it also appears on a phone, which has
      // no Ctrl+P.
      return 'Розшифровку показників для звірки відкрито в новій вкладці '
          'браузера — надрукуйте її командою «Друк» браузера';
    }
    return frame(html);
  }

  /// An iOS app window: the system viewer, or a window for a tap.
  String _inViewer(String url) {
    if (browser.openTab(url)) return viewerMessage;
    browser.offerFile(
      FileOffer(
        title: 'Друкована форма готова',
        text: 'Відкрийте її й надрукуйте: «Поділитися» → «Друк».',
        actions: [FileOfferAction('Відкрити', () => browser.openTab(url))],
      ),
    );
    return 'Друкована форма готова — натисніть «Відкрити» у вікні внизу';
  }

  static const viewerMessage =
      'Друковану форму відкрито в переглядачі — надрукуйте її: «Поділитися» '
      '→ «Друк», повернутися — «Готово»';
}
