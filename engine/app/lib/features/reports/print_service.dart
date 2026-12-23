/// Sends a print-ready HTML document to the printer.
///
/// On web the document is printed from a hidden frame through the browser's
/// print dialog; in an installed app on an iPhone or an iPad, where
/// `window.print()` does nothing, it opens in the system viewer instead
/// (`print_service_browser.dart`). On desktop it is written to a temporary file
/// and opened in the default browser, where it is printed with Ctrl+P. Returns
/// a Ukrainian message describing what happened.
library;

export 'print_failure.dart';
export 'print_service_io.dart'
    if (dart.library.js_interop) 'print_service_web.dart';
