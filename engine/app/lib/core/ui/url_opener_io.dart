import 'open_target.dart';
import 'system_open_io.dart';

/// Desktop: the system's default handler for an `http(s)` or `mailto`
/// address ([isOpenableUrl]); `false` for another one or when it failed to
/// start.
Future<bool> openExternalUrl(String url) async =>
    isOpenableUrl(url) && await openWithDefaultApp(url.trim());

/// The address of the running page, if the client is a web page.
Uri? currentPageUri() => null;

/// The desktop client is not a page: there is nothing to reload.
void reloadPage() {}
