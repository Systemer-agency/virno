import '../reports/print_service_web.dart';

/// Web: opens the HTML in a new browser tab (a `blob:` address); uses the
/// hidden frame of [printInFrame] if the browser blocked the tab, or the system
/// viewer in an iOS app window ([webHtmlPrinter]).
Future<String> openPrintout(String html) => webHtmlPrinter.openPrintout(html);
