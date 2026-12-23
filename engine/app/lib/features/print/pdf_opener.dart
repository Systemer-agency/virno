import 'dart:async';
import 'dart:typed_data';

import '../../core/api/ledger_api.dart';
import '../../core/json.dart';
import '../../core/models/print.dart';
import '../../core/ui/file_saver_browser.dart';
import '../../core/ui/pwa/app_window.dart';
import 'print_target.dart';

export 'print_target.dart';

/// Opens a print form rendered by the server for viewing and printing.
///
/// Returns a Ukrainian message for the user; failures are thrown
/// (`RpcException`, [PdfOpenFailure], [PdfPopupBlocked]).
abstract interface class PdfOpener {
  Future<String> open(PrintTarget target);
}

/// An opener that can also save the PDF under its own file name, as the web
/// client does: the browser's viewer in a `blob:` tab saves under a name it
/// picks itself, so «Зберегти PDF» is a separate action.
abstract interface class SavablePdfOpener implements PdfOpener {
  /// Opens [target]; the result can save the same file afterwards.
  Future<OpenedPdf> openSavable(PrintTarget target);

  /// Saves [target] as a file under its name, without opening it.
  Future<String> save(PrintTarget target);
}

/// A print form opened in a browser tab.
class OpenedPdf {
  const OpenedPdf({
    required this.message,
    required this.fileName,
    required this.save,
    this.saveLabel = 'Зберегти PDF',
  });

  /// For the user: what was opened.
  final String message;

  /// The name [save] gives the file ([safePdfFileName]).
  final String fileName;

  /// Saves the opened file under [fileName] — or hands it to «Поділитися»
  /// where the window has no downloads; returns the message.
  final String Function() save;

  /// The label of the action that runs [save]: «Зберегти PDF», «Поділитися» (an
  /// iOS app window, Android); `null` means there is no action.
  final String? saveLabel;
}

/// The PDF could not be shown; [message] is for the user.
class PdfOpenFailure implements Exception {
  const PdfOpenFailure(this.message);

  final String message;

  @override
  String toString() => message;
}

/// The browser blocked the new tab. [retry] opens it again: call it from a user
/// gesture (a snack bar action), which pop-up blockers allow. [save], if given,
/// saves the file instead, for when the tab is blocked again.
class PdfPopupBlocked implements Exception {
  const PdfPopupBlocked(
    this.uri,
    this.retry, {
    this.save,
    this.saveLabel = 'Зберегти PDF',
    this.notice,
  });

  final Uri uri;
  final bool Function() retry;
  final String Function()? save;

  /// The label of the action that runs [save].
  final String saveLabel;

  /// The message to show instead of the one about pop-ups: an iOS app window
  /// has no pop-up settings and needs a tap («Відкрити») after the request.
  final String? notice;

  String get message =>
      notice ??
      'Браузер заблокував нову вкладку з друкованою формою. Дозвольте '
          'спливні вікна для цього сайту або натисніть «Відкрити».';

  @override
  String toString() => message;
}

/// The PDF of [target] over RPC with the session's token: `print.document`,
/// `print.report` or `print.catalogItem`. Throws [PdfOpenFailure] when the
/// server returned something else.
Future<PrintedFile> fetchPrintForm(LedgerApi api, PrintTarget target) async {
  final file = switch (target) {
    DocumentPrint(:final docId, :final form, :final language) =>
      await api.printDocument(docId, form: form, language: language),
    ReportPrint(:final code, :final params, :final form, :final language) =>
      await api.printReport(code, params, form: form, language: language),
    CatalogPrint(:final type, :final id, :final form) => PrintedFile.fromJson(
      asJsonMap(
        await api.rpc.call('print.catalogItem', {
          'type': type,
          'id': id,
          'form': ?form,
        }),
      ),
    ),
  };
  if (!file.isPdf) {
    throw const PdfOpenFailure('Сервер повернув файл, що не є PDF');
  }
  return file;
}

/// What a web page can do with a PDF: `blob:` addresses, a new tab, a
/// download under a name and «Поділитися» (`WebFileBrowser` of
/// `core/ui/file_saver_web.dart`; tests give a fake).
typedef PdfBrowser = FileBrowser;

/// Web: the PDF comes over RPC, as on desktop (without a print ticket), and
/// goes wherever the window shows a PDF ([AppWindow]):
///
/// - a desktop browser or app window, Safari on iOS: a `blob:` address in a new
///   tab, which is the browser's own viewer with preview and printing; [save]
///   and [OpenedPdf.save] save it under the server's file name
///   ([safePdfFileName], as [FilePdfOpener]);
/// - an iOS app window: the same `blob:` address. iOS shows it in the system
///   viewer, where «Готово» returns to the program, and printing, saving and
///   sending are under the viewer's «Поділитися» (`window.print()` and
///   downloads do nothing there); the program's «Поділитися» also hands the
///   file over;
/// - Android: a download under the server's name, with a message saying where
///   it went, because Chrome there sends a PDF to its downloads anyway and may
///   leave an empty tab. «Поділитися» opens it in another app.
///
/// The addresses of the last [keptUrls] forms stay valid, so their tabs can be
/// reloaded (F5) while the program's tab is open.
class BlobPdfOpener implements SavablePdfOpener {
  BlobPdfOpener({
    required this.api,
    required this.browser,
    AppWindow Function()? window,
  }) : window = window ?? (() => AppWindow.desktopTab),
       _urls = BlobUrls(browser, kept: keptUrls);

  final LedgerApi api;
  final PdfBrowser browser;

  /// The current window ([AppWindow]); a desktop tab if not given.
  final AppWindow Function() window;

  static const keptUrls = 20;

  static const _pdf = 'application/pdf';

  final BlobUrls _urls;

  String _keep(Uint8List bytes) => _urls.keep(bytes, _pdf);

  String Function() _saver(String url, String name, String pages) => () {
    browser.download(url, name);
    return savedMessage(name, pages);
  };

  /// Shares the file through «Поділитися», started by tapping an action; the
  /// message says it opened.
  String Function()? _sharer(Uint8List bytes, String name) =>
      browser.canShareFile(name, _pdf)
      ? () {
          unawaited(browser.shareFile(bytes, name, _pdf));
          return 'Відкрито «Поділитися» для «$name»';
        }
      : null;

  /// «Збережено «…» (2 сторінки) у завантаження браузера».
  static String savedMessage(String name, String pages) =>
      'Збережено «$name»$pages у завантаження браузера';

  /// Android: the PDF is in the downloads of the device.
  static String savedOnAndroid(String name, String pages) =>
      'PDF «$name»$pages збережено в «Завантаження» пристрою — відкрийте '
      'його з повідомлення браузера або з програми «Файли»';

  @override
  Future<String> open(PrintTarget target) async =>
      (await openSavable(target)).message;

  @override
  Future<OpenedPdf> openSavable(PrintTarget target) async {
    final file = await fetchPrintForm(api, target);
    final name = safePdfFileName(file.fileName);
    final pages = _pagesNote(file);
    final url = _keep(file.bytes);
    final w = window();
    if (!w.pdfTab) {
      browser.download(url, name);
      final share = _sharer(file.bytes, name);
      return OpenedPdf(
        message: savedOnAndroid(name, pages),
        fileName: name,
        save: share ?? () => savedOnAndroid(name, pages),
        saveLabel: share == null ? null : 'Поділитися',
      );
    }
    if (w.iosApp) {
      final share = _sharer(file.bytes, name);
      if (!browser.openTab(url)) {
        throw PdfPopupBlocked(
          Uri.parse(url),
          () => browser.openTab(url),
          save: share,
          saveLabel: 'Поділитися',
          notice:
              'Друкована форма «$name» готова — натисніть «Відкрити», щоб '
              'переглянути, надрукувати чи надіслати її',
        );
      }
      return OpenedPdf(
        message:
            'Відкрито «$name»$pages. Надрукувати, зберегти у «Файли» чи '
            'надіслати — кнопка «Поділитися» переглядача, повернутися — '
            '«Готово»',
        fileName: name,
        save: share ?? () => 'Відкрито «$name»$pages',
        saveLabel: share == null ? null : 'Поділитися',
      );
    }
    final save = _saver(url, name, pages);
    if (!browser.openTab(url)) {
      throw PdfPopupBlocked(
        Uri.parse(url),
        () => browser.openTab(url),
        save: save,
      );
    }
    return OpenedPdf(
      // In a `blob:` tab the viewer's own «Завантажити» offers the address's
      // random name (Chrome 157: `<uuid>.pdf`; pdf.js of Firefox:
      // `document.pdf`), not the server's name, so the message says where to
      // get the right one.
      message:
          'Відкрито «$name»$pages у новій вкладці. Зберегти файл під цим '
          'іменем — «Зберегти PDF»',
      fileName: name,
      save: save,
    );
  }

  @override
  Future<String> save(PrintTarget target) async {
    final file = await fetchPrintForm(api, target);
    final name = safePdfFileName(file.fileName);
    final pages = _pagesNote(file);
    final w = window();
    if (w.downloads) {
      final message = _saver(_keep(file.bytes), name, pages)();
      return w.device == AppDevice.android
          ? savedOnAndroid(name, pages)
          : message;
    }
    // In an iOS app window, «Поділитися» opens immediately. If the browser
    // wants a tap (the earlier one was spent on the request), «Відкрити» in the
    // snack bar shows the system viewer, and «Поділитися» hands the file over.
    if (browser.canShareFile(name, _pdf)) {
      switch (await browser.shareFile(file.bytes, name, _pdf)) {
        case ShareOutcome.shared:
          return 'PDF «$name»$pages передано в «Поділитися»';
        case ShareOutcome.cancelled:
          return 'PDF «$name» не збережено: «Поділитися» закрито';
        case ShareOutcome.needsTap || ShareOutcome.unsupported:
          break;
      }
    }
    final url = _keep(file.bytes);
    throw PdfPopupBlocked(
      Uri.parse(url),
      () => browser.openTab(url),
      save: _sharer(file.bytes, name),
      saveLabel: 'Поділитися',
      notice:
          'PDF «$name» готовий — натисніть «Відкрити» і збережіть його '
          'кнопкою «Поділитися» переглядача',
    );
  }
}

/// Desktop: the PDF (`print.document` / `print.report`) is written to the
/// application's temporary folder and opened with the system viewer
/// (`xdg-open` on Linux).
class FilePdfOpener implements PdfOpener {
  const FilePdfOpener({
    required this.api,
    required this.writeFile,
    required this.launch,
  });

  final LedgerApi api;

  /// Saves [bytes] as [fileName] in the temporary print folder and returns
  /// the full path.
  final Future<String> Function(String fileName, Uint8List bytes) writeFile;

  /// Opens [path] with the system viewer; `false` when that failed.
  final Future<bool> Function(String path) launch;

  @override
  Future<String> open(PrintTarget target) async {
    final file = await fetchPrintForm(api, target);
    final name = safePdfFileName(file.fileName);
    final path = await writeFile(name, file.bytes);
    final pages = _pagesNote(file);
    if (await launch(path)) {
      return 'Відкрито «$name»$pages';
    }
    return 'PDF збережено: $path$pages. Відкрийте його переглядачем PDF, '
        'щоб переглянути й надрукувати.';
  }
}

/// ` (2 сторінки)` after the file name; empty when the server did not say.
String _pagesNote(PrintedFile file) =>
    file.pages > 0 ? ' (${pagesLabel(file.pages)})' : '';

/// Makes [name] usable as a file name on any desktop system: path separators
/// and reserved characters become `_`, and the `.pdf` extension is kept.
String safePdfFileName(String name) {
  final ext = RegExp(r'\.pdf$', caseSensitive: false).firstMatch(name.trim());
  final stem = (ext == null ? name : name.trim().substring(0, ext.start))
      .replaceAll(RegExp(r'[/\\:*?"<>|\x00-\x1F]'), '_')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim()
      // A leading dot would hide the file.
      .replaceFirst(RegExp(r'^\.+'), '')
      .trim();
  return '${stem.isEmpty ? 'Друкована форма' : stem}${ext?.group(0) ?? '.pdf'}';
}

/// `1 сторінка`, `2 сторінки`, `5 сторінок`.
String pagesLabel(int n) {
  final mod10 = n % 10;
  final mod100 = n % 100;
  final word = mod10 == 1 && mod100 != 11
      ? 'сторінка'
      : (mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14))
      ? 'сторінки'
      : 'сторінок';
  return '$n $word';
}
