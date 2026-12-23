import 'local_backend.dart';

/// A browser tab is closed by the accountant, not by the page.
void closeDesktopWindow() {}

/// The browser client is served by `ledgerd` itself: it never starts one.
Future<LocalBackendStart> startLocalBackend({String? dataDir}) async =>
    const LocalBackendFailed(
      'Веб-клієнт не запускає сервер обліку: його відкриває сам сервер.',
    );
