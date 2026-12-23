/// The browser (web) or the operating system (desktop) of the client, for a
/// bug report.
library;

export 'user_agent_io.dart' if (dart.library.js_interop) 'user_agent_web.dart';
