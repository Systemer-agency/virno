/// This client's session token: `<baseId>.<secret>` from `auth.login` /
/// `auth.firstUser.create`. There is one holder per app; the HTTP client reads
/// it for every request (`Authorization: Bearer`). The auth feature
/// (`features/auth/auth_controller.dart`) is the only writer.
class SessionToken {
  String? _value;
  final _listeners = <void Function()>[];

  String? get value => _value;

  /// The database of [token] (`<baseId>.<secret>` → `baseId`); `''` without a
  /// token (a server with one database and no login).
  static String baseOf(String? token) {
    if (token == null || token.isEmpty) return '';
    final dot = token.indexOf('.');
    return dot < 0 ? token : token.substring(0, dot);
  }

  set value(String? token) {
    if (token == _value) return;
    _value = token;
    for (final l in List.of(_listeners)) {
      l();
    }
  }

  /// The listener is called after every change of [value] (the poller starts
  /// over).
  void addListener(void Function() listener) => _listeners.add(listener);

  void removeListener(void Function() listener) => _listeners.remove(listener);
}
