/// The reconciliation printout of a regulated form (the values of a built
/// package): a new browser tab on web, the default browser on desktop. The
/// accountant prints it there (Ctrl+P), like the PDF of a document.
///
/// On web the page is not printed from a hidden frame of the client, because
/// `window.print()` holds the whole client until the print dialog closes, and
/// if the browser never shows the dialog (a browser driven by automation),
/// «Друк…» would spin forever and only a reload would help. A browser that
/// blocks the new tab gets the frame.
library;

export 'regforms_print_io.dart'
    if (dart.library.js_interop) 'regforms_print_web.dart';
