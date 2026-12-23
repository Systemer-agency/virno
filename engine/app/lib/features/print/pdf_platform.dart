/// The platform's way of showing a PDF print form: a new browser tab on
/// web, the system PDF viewer on desktop (see `pdf_opener.dart`).
library;

export 'pdf_platform_io.dart'
    if (dart.library.js_interop) 'pdf_platform_web.dart';
