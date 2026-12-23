/// The access token of the local clients of `ledgerd app`
/// (`engine/crates/server/src/local_token.rs`, engine/docs/help/19-admin.md,
/// «Безпека»). The server treats a loopback request as coming from «this
/// computer» (the user at the program's screen, who may stop it, give the first
/// password and set the password of the server administrator at the first
/// start) only when it carries this token in [localTokenHeader]. Without it the
/// client still logs in and works, as a colleague on the local network would.
///
/// Where the client gets it:
/// * the desktop window: from the line `ledgerd app` printed when it started
///   (`LocalBackendRunning.localToken`), only while it talks to that local
///   server;
/// * the embedded web client: from the address the program opened the browser
///   with (`?localToken=…`, [pageLocalToken]). It is kept in the local storage
///   of the origin (`StoreKeys.localToken`) for tabs opened later and removed
///   from the address bar at once.
library;

import 'local_token_page_io.dart'
    if (dart.library.js_interop) 'local_token_page_web.dart';

/// The request header that carries the token.
const localTokenHeader = 'X-Oblik-Local-Token';

/// The query parameter of the address the program opens the browser with.
const localTokenQuery = 'localToken';

/// The token the page address carried when the client started (`null` if there
/// is none, or this is not a web page). Read once: the first read removes the
/// parameter from the address bar, so a bookmark or a copied address never
/// carries the token.
final String? pageLocalToken = takeLocalTokenFromPage(localTokenQuery);

/// [value] when it can be a token: the text `ledgerd` makes (base64url, 43
/// characters and up to 128), `null` otherwise.
String? validLocalToken(String? value) {
  if (value == null || value.length < 43 || value.length > 128) return null;
  return RegExp(r'^[A-Za-z0-9_-]+$').hasMatch(value) ? value : null;
}
