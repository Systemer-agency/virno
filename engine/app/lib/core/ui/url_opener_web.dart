import 'package:web/web.dart' as web;

import 'open_target.dart';

/// Web: a new tab for an `http(s)` or `mailto` address ([isOpenableUrl]);
/// `false` for another one or when a pop-up blocker refused it.
Future<bool> openExternalUrl(String url) async =>
    isOpenableUrl(url) && web.window.open(url.trim(), '_blank') != null;

/// The address of the running page (to reopen it in another tab).
Uri? currentPageUri() => Uri.tryParse(web.window.location.href);

/// Loads the page again from the server (a new version of the client).
void reloadPage() => web.window.location.reload();
