import 'dart:collection';
import 'dart:typed_data';

import 'pwa/app_window.dart';

/// What `navigator.share` did with a file.
enum ShareOutcome {
  /// The user chose where the file goes (save to «Файли», mail, print).
  shared,

  /// The user closed «Поділитися» without a choice.
  cancelled,

  /// The browser refused without a tap of the user: the tap that started
  /// the action was spent on the request to the server. A second tap
  /// ([FileOffer]) shares it.
  needsTap,

  /// No Web Share with files here, or not for this type of file.
  unsupported,
}

/// A button of a [FileOffer]; [run] is called from the tap itself, so a
/// browser lets it open a tab or «Поділитися».
final class FileOfferAction {
  const FileOfferAction(this.label, this.run);

  final String label;
  final void Function() run;
}

/// A small window over the program that offers a ready file to open or share
/// when the browser requires a user tap for it (an iOS app window after a
/// server request). «Закрити», a tap beside it or any of its buttons closes it.
final class FileOffer {
  const FileOffer({
    required this.title,
    required this.text,
    required this.actions,
  });

  final String title;
  final String text;
  final List<FileOfferAction> actions;
}

/// What a web page can do with a file: `blob:` addresses, a new tab, a download
/// under a name, «Поділитися» (Web Share with files) and a window for a second
/// tap. The real implementation is `WebFileBrowser` (`file_saver_web.dart`);
/// tests pass a fake.
abstract interface class FileBrowser {
  /// A `blob:` address of [bytes] of the media [type].
  String objectUrl(Uint8List bytes, {String type = 'application/pdf'});

  /// Frees an address of [objectUrl].
  void revokeUrl(String url);

  /// Opens [url] in a new tab (the system viewer of an iOS app window);
  /// `false` when the browser blocked it.
  bool openTab(String url);

  /// Saves [url] as a file named [fileName] (`<a download>`).
  void download(String url, String fileName);

  /// Whether «Поділитися» takes a file named [fileName] of [type]
  /// (`navigator.canShare`).
  bool canShareFile(String fileName, String type);

  /// «Поділитися» with the file: saving to «Файли», mail, messengers,
  /// printing.
  Future<ShareOutcome> shareFile(Uint8List bytes, String fileName, String type);

  /// Shows [offer] over the program.
  void offerFile(FileOffer offer);
}

/// The `blob:` addresses of the last [kept] files stay valid, so a tab or a
/// viewer that shows one can reload it while the program is open; older
/// ones are freed.
final class BlobUrls {
  BlobUrls(this.browser, {this.kept = 20});

  final FileBrowser browser;
  final int kept;
  final _urls = Queue<String>();

  String keep(Uint8List bytes, String type) {
    final url = browser.objectUrl(bytes, type: type);
    _urls.addLast(url);
    while (_urls.length > kept) {
      browser.revokeUrl(_urls.removeFirst());
    }
    return url;
  }
}

/// The media type without parameters: a file for «Поділитися» is
/// `text/csv`, not `text/csv;charset=utf-8`.
String bareMediaType(String type) => type.split(';').first.trim();

/// Files in the web client, saved where this window can save them and opened
/// where it can show them ([AppWindow]):
///
/// - a desktop browser, a desktop app window, Safari on iOS: a download and a
///   new tab;
/// - Android: a download and a message saying where the file went; a PDF is
///   downloaded rather than opened in a tab (Chrome there leaves an empty tab);
/// - an iOS app window, which has no downloads: «Поділитися» (save to «Файли»,
///   print, send) and the system viewer, through a [FileOffer] when the browser
///   wants a tap.
final class BrowserFiles {
  BrowserFiles({required this.browser, required this.window})
    : _urls = BlobUrls(browser);

  final FileBrowser browser;

  /// The current window, read on every action (a desktop tab may move into an
  /// app window).
  final AppWindow Function() window;

  final BlobUrls _urls;

  /// Saves [bytes] as [fileName]; returns the message for the user.
  Future<String> save(String fileName, Uint8List bytes, String type) async {
    final w = window();
    if (!w.downloads) return handOff(fileName, bytes, type);
    browser.download(_urls.keep(bytes, type), fileName);
    return switch (w.device) {
      AppDevice.android => savedOnAndroid(fileName),
      _ => 'Файл «$fileName» передано браузеру для завантаження',
    };
  }

  /// Opens [bytes] (an attachment) where this window shows files; returns
  /// the message for the user.
  Future<String> open(String fileName, Uint8List bytes, String type) async {
    final w = window();
    final media = bareMediaType(type);
    if (!w.pdfTab && media == 'application/pdf') {
      browser.download(_urls.keep(bytes, type), fileName);
      return savedOnAndroid(fileName);
    }
    final url = _urls.keep(bytes, type);
    if (browser.openTab(url)) {
      return w.iosApp
          ? 'Файл «$fileName» відкрито в переглядачі. Зберегти чи надіслати '
                '— «Поділитися», повернутися — «Готово»'
          : 'Файл «$fileName» відкрито в новій вкладці';
    }
    if (!w.iosApp) {
      return 'Браузер заблокував нову вкладку: дозвольте спливні вікна або '
          'збережіть файл';
    }
    browser.offerFile(
      FileOffer(
        title: 'Файл «$fileName» готовий',
        text:
            'Відкрийте його в переглядачі або збережіть у «Файли» чи '
            'надішліть.',
        actions: [
          FileOfferAction('Відкрити', () => browser.openTab(url)),
          if (browser.canShareFile(fileName, media))
            FileOfferAction(
              'Поділитися…',
              () => browser.shareFile(bytes, fileName, media),
            ),
        ],
      ),
    );
    return 'Файл «$fileName» готовий — натисніть «Відкрити» у вікні внизу';
  }

  /// In an iOS app window: opens «Поділитися» with the file immediately or,
  /// when the browser wants a tap or has no Web Share with files, shows a
  /// [FileOffer] with «Поділитися…» and «Відкрити» (the system viewer has its
  /// own «Поділитися»).
  Future<String> handOff(String fileName, Uint8List bytes, String type) async {
    final media = bareMediaType(type);
    final canShare = browser.canShareFile(fileName, media);
    if (canShare) {
      switch (await browser.shareFile(bytes, fileName, media)) {
        case ShareOutcome.shared:
          return 'Файл «$fileName» передано в «Поділитися»';
        case ShareOutcome.cancelled:
          return 'Файл «$fileName» не збережено: «Поділитися» закрито';
        case ShareOutcome.needsTap || ShareOutcome.unsupported:
          break;
      }
    }
    final url = _urls.keep(bytes, type);
    browser.offerFile(
      FileOffer(
        title: 'Файл «$fileName» готовий',
        text: canShare
            ? 'Збережіть його у «Файли», надішліть чи надрукуйте.'
            : 'Відкрийте його й збережіть кнопкою «Поділитися» переглядача.',
        actions: [
          if (canShare)
            FileOfferAction(
              'Поділитися…',
              () => browser.shareFile(bytes, fileName, media),
            ),
          FileOfferAction('Відкрити', () => browser.openTab(url)),
        ],
      ),
    );
    return 'Файл «$fileName» готовий — виберіть у вікні внизу, що з ним '
        'зробити';
  }

  /// Android: where a downloaded file is.
  static String savedOnAndroid(String fileName) =>
      'Файл «$fileName» збережено в «Завантаження» пристрою — відкрийте його '
      'з повідомлення браузера або з програми «Файли»';
}
