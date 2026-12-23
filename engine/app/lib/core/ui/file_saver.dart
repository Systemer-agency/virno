/// Saves generated text files (CSV exports and the like).
///
/// On the web the browser downloads the file; an installed app on an iPhone or
/// an iPad has no downloads, so there it goes to «Поділитися»
/// (`file_saver_browser.dart`). On desktop it is written to the user's
/// Downloads folder (or home directory). Returns a Ukrainian message saying
/// where the file went.
library;

export 'file_saver_io.dart' if (dart.library.js_interop) 'file_saver_web.dart';
