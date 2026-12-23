import 'package:web/web.dart' as web;

import 'local_token.dart';

/// Web: the parameter [name] of the page address, removed from the address bar
/// at once so that neither a bookmark nor a copied address carries it
/// (`local_token.dart`). It uses `history.replaceState` with the entry's state
/// unchanged (the router keeps its own there); the other parameters and the
/// route after `#` stay.
String? takeLocalTokenFromPage(String name) {
  final uri = Uri.tryParse(web.window.location.href);
  if (uri == null || !uri.queryParameters.containsKey(name)) return null;
  final token = validLocalToken(uri.queryParameters[name]);
  final rest = Map.of(uri.queryParameters)..remove(name);
  final query = rest.isEmpty ? '' : '?${Uri(queryParameters: rest).query}';
  final fragment = uri.hasFragment ? '#${uri.fragment}' : '';
  web.window.history.replaceState(
    web.window.history.state,
    '',
    '${uri.path}$query$fragment',
  );
  return token;
}
