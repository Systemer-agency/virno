import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

import 'file_saver_browser.dart';
import 'pwa/app_window.dart';

/// The files of this page: a download where the window saves files,
/// «Поділитися» in an iOS app window ([BrowserFiles]).
final webFiles = BrowserFiles(
  browser: const WebFileBrowser(),
  window: probeAppWindow,
);

/// Saves [bytes] unchanged (such as a DPS XML file in windows-1251 or a ZIP
/// package): a browser download, or «Поділитися» in an iOS app window.
Future<String> saveBytesFile(
  String fileName,
  List<int> bytes, {
  String mimeType = 'application/octet-stream',
}) => webFiles.save(
  fileName,
  bytes is Uint8List ? bytes : Uint8List.fromList(bytes),
  mimeType,
);

/// Saves [content] (UTF-8 with BOM so spreadsheet apps detect the
/// encoding), as [saveBytesFile].
Future<String> saveTextFile(
  String fileName,
  String content, {
  String mimeType = 'text/csv',
}) => webFiles.save(
  fileName,
  Uint8List.fromList([0xEF, 0xBB, 0xBF, ...utf8.encode(content)]),
  '$mimeType;charset=utf-8',
);

/// The page's [FileBrowser]: `URL.createObjectURL`, `window.open`,
/// `<a download>`, `navigator.share` and its own window over the program for a
/// second tap.
class WebFileBrowser implements FileBrowser {
  const WebFileBrowser();

  @override
  String objectUrl(Uint8List bytes, {String type = 'application/pdf'}) =>
      web.URL.createObjectURL(
        web.Blob(<JSAny>[bytes.toJS].toJS, web.BlobPropertyBag(type: type)),
      );

  @override
  void revokeUrl(String url) => web.URL.revokeObjectURL(url);

  /// `noopener` is not requested: with it `window.open` always returns
  /// `null`, and a blocked tab could not be told from an opened one.
  @override
  bool openTab(String url) => web.window.open(url, '_blank') != null;

  @override
  void download(String url, String fileName) {
    final link = web.HTMLAnchorElement()
      ..href = url
      ..download = fileName;
    link.style.display = 'none';
    web.document.body?.append(link);
    link.click();
    link.remove();
  }

  web.ShareData _data(Uint8List bytes, String fileName, String type) =>
      web.ShareData(
        files: <web.File>[
          web.File(
            <JSAny>[bytes.toJS].toJS,
            fileName,
            web.FilePropertyBag(type: type),
          ),
        ].toJS,
      );

  @override
  bool canShareFile(String fileName, String type) {
    final navigator = web.window.navigator;
    if (!(navigator as JSObject).has('canShare') ||
        !(navigator as JSObject).has('share')) {
      return false;
    }
    try {
      return navigator.canShare(_data(Uint8List(0), fileName, type));
    } on Object {
      return false;
    }
  }

  @override
  Future<ShareOutcome> shareFile(
    Uint8List bytes,
    String fileName,
    String type,
  ) {
    final done = Completer<ShareOutcome>();
    try {
      final promise = web.window.navigator.share(_data(bytes, fileName, type));
      // `then` with both callbacks: the reason of a rejection arrives as a
      // JS value, which tells a refused tap from a closed sheet.
      (promise as JSObject).callMethod<JSAny?>(
        'then'.toJS,
        ((JSAny? _) => done.complete(ShareOutcome.shared)).toJS,
        ((JSAny? reason) => done.complete(_outcome(reason))).toJS,
      );
    } on Object {
      done.complete(ShareOutcome.unsupported);
    }
    return done.future;
  }

  static ShareOutcome _outcome(JSAny? reason) {
    if (reason == null || !reason.isA<web.DOMException>()) {
      return ShareOutcome.unsupported;
    }
    return switch ((reason as web.DOMException).name) {
      'AbortError' => ShareOutcome.cancelled,
      'NotAllowedError' => ShareOutcome.needsTap,
      _ => ShareOutcome.unsupported,
    };
  }

  static const _offerId = 'oblik-file-offer';

  /// A plain DOM window over the program's canvas. The savers are plain
  /// functions with no `BuildContext` for a dialog or a snack bar action, and a
  /// tap on a button of the page is a fresh user gesture, so the browser lets
  /// it open a tab or «Поділитися».
  @override
  void offerFile(FileOffer offer) {
    web.document.getElementById(_offerId)?.remove();
    final backdrop = web.HTMLDivElement()
      ..id = _offerId
      ..setAttribute('role', 'dialog')
      ..setAttribute('aria-modal', 'true')
      ..setAttribute('aria-label', offer.title);
    backdrop.style.cssText =
        'position:fixed;inset:0;z-index:2147483647;display:flex;'
        'align-items:flex-end;justify-content:center;box-sizing:border-box;'
        'padding:16px 16px max(16px,env(safe-area-inset-bottom));'
        'background:rgba(15,23,42,.45);'
        'font:15px/1.4 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,'
        'sans-serif;';
    void close() => backdrop.remove();
    backdrop.onclick = ((web.MouseEvent e) {
      if (e.target == backdrop) close();
    }).toJS;
    final card = web.HTMLDivElement();
    card.style.cssText =
        'width:100%;max-width:420px;box-sizing:border-box;padding:16px;'
        'border-radius:12px;background:#fff;color:#0f172a;'
        'box-shadow:0 8px 32px rgba(15,23,42,.3);';
    final title = web.HTMLDivElement()..textContent = offer.title;
    title.style.cssText =
        'font-weight:600;font-size:16px;margin-bottom:4px;'
        'overflow-wrap:anywhere;';
    final text = web.HTMLDivElement()..textContent = offer.text;
    text.style.cssText = 'color:#334155;margin-bottom:12px;';
    final row = web.HTMLDivElement();
    row.style.cssText = 'display:flex;flex-wrap:wrap;gap:8px;';
    web.HTMLButtonElement button(String label, {required bool primary}) {
      final b = web.HTMLButtonElement()
        ..type = 'button'
        ..textContent = label;
      b.style.cssText =
          'flex:1 1 auto;min-height:44px;padding:0 16px;border-radius:8px;'
          'font:inherit;font-weight:600;cursor:pointer;'
          '${primary ? 'border:0;background:#2563eb;color:#fff;' : 'border:1px solid #cbd5e1;background:#fff;color:#0f172a;'}';
      return b;
    }

    for (final (i, action) in offer.actions.indexed) {
      final b = button(action.label, primary: i == 0)
        ..setAttribute('data-oblik-offer', action.label);
      b.onclick = ((web.MouseEvent _) {
        close();
        action.run();
      }).toJS;
      row.append(b);
    }
    final dismiss = button('Закрити', primary: false)
      ..setAttribute('data-oblik-offer', 'Закрити');
    dismiss.onclick = ((web.MouseEvent _) => close()).toJS;
    row.append(dismiss);
    card
      ..append(title)
      ..append(text)
      ..append(row);
    backdrop.append(card);
    web.document.body?.append(backdrop);
    (row.firstElementChild as web.HTMLElement?)?.focus();
  }
}
