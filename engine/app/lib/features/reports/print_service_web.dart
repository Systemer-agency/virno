import 'dart:async';
import 'dart:js_interop';

import 'package:web/web.dart' as web;

import '../../core/ui/file_saver_web.dart';
import '../../core/ui/pwa/app_window.dart';
import 'print_failure.dart';
import 'print_service_browser.dart';

/// The print-ready HTML of this page where its window prints
/// ([BrowserHtmlPrinter]).
final webHtmlPrinter = BrowserHtmlPrinter(
  browser: const WebFileBrowser(),
  window: probeAppWindow,
  frame: printInFrame,
);

/// Prints [html]: from a hidden frame through the browser's print dialog;
/// in an iOS app window, which has no print dialog, in the system viewer.
Future<String> printHtml(String html) => webHtmlPrinter.print(html);

/// Prints [html] from a hidden iframe: no pop-up window is needed and the
/// browser shows its regular print dialog for the document only.
Future<String> printInFrame(String html) async {
  final frame = web.HTMLIFrameElement()
    ..style.position = 'fixed'
    ..style.right = '0'
    ..style.bottom = '0'
    ..style.width = '0'
    ..style.height = '0'
    ..style.border = '0'
    ..setAttribute('aria-hidden', 'true');
  final loaded = Completer<void>();
  frame.onload = ((web.Event _) {
    if (!loaded.isCompleted) loaded.complete();
  }).toJS;
  frame.srcdoc = html.toJS;
  web.document.body?.append(frame);
  await loaded.future.timeout(
    const Duration(seconds: 10),
    onTimeout: () =>
        throw const PrintFailure('Не вдалося підготувати документ до друку'),
  );
  final window = frame.contentWindow;
  if (window == null) {
    frame.remove();
    throw const PrintFailure('Браузер не дозволив друк документа');
  }
  window.focus();
  window.print();
  // print() blocks until the dialog closes in most browsers; remove the frame
  // afterwards, with a delay for browsers that print asynchronously.
  Timer(const Duration(minutes: 1), () => frame.remove());
  return 'Документ передано на друк';
}
