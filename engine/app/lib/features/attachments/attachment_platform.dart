/// What the platform does with a file: shows a PDF inside the program (web: the
/// browser's viewer in a frame of the dialog), opens a file with the system and
/// accepts files dropped on the panel (web).
library;

export 'attachment_platform_io.dart'
    if (dart.library.js_interop) 'attachment_platform_web.dart';
