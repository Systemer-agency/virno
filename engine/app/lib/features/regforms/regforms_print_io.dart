import '../reports/print_service.dart';

/// Desktop: the HTML goes to the default browser ([printHtml]).
Future<String> openPrintout(String html) => printHtml(html);
