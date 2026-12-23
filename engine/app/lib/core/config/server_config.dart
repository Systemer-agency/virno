/// Address of the `ledgerd` server.
///
/// Priority: the page's own origin in the embedded build
/// (`--dart-define=OBLIK_EMBEDDED=true`) → value saved in
/// settings → the local `ledgerd` a desktop build started
/// (`--dart-define=OBLIK_DESKTOP=true`, `core/local_backend`) →
/// `--dart-define=LEDGER_URL=…` → [defaultUrl].
abstract final class ServerConfig {
  static const defaultUrl = 'http://127.0.0.1:8080';

  /// Compile-time override (`--dart-define=LEDGER_URL=http://host:port`).
  static const compileTimeUrl = String.fromEnvironment('LEDGER_URL');

  /// The web client is served by `ledgerd` itself (app mode): the API is on the
  /// same origin, whichever port the server picked.
  static const embedded = bool.fromEnvironment('OBLIK_EMBEDDED');

  /// The desktop «one click» build: unless a remote server is saved in the
  /// settings, the client starts `ledgerd` from its own folder
  /// (`core/local_backend`).
  static const desktop = bool.fromEnvironment('OBLIK_DESKTOP');

  /// Origin of the page in the embedded web build, otherwise `null`.
  static Uri? get embeddedOrigin {
    if (!embedded) return null;
    final base = Uri.base;
    if (base.scheme != 'http' && base.scheme != 'https') return null;
    return Uri(scheme: base.scheme, host: base.host, port: base.port);
  }

  /// URL used when nothing is saved in settings.
  static Uri get initial {
    final origin = embeddedOrigin;
    if (origin != null) return origin;
    if (compileTimeUrl.isNotEmpty) {
      final parsed = tryParse(compileTimeUrl);
      if (parsed != null) return parsed;
    }
    return Uri.parse(defaultUrl);
  }

  /// Validation message for a user-entered URL, or `null` if valid.
  static String? validate(String input) {
    final s = input.trim();
    if (s.isEmpty) return 'Вкажіть адресу сервера';
    final uri = Uri.tryParse(s);
    if (uri == null || !uri.hasScheme || uri.host.isEmpty) {
      return 'Адреса має виглядати як http://127.0.0.1:8080';
    }
    if (uri.scheme != 'http' && uri.scheme != 'https') {
      return 'Підтримуються лише протоколи http і https';
    }
    if (uri.hasQuery || uri.hasFragment) {
      return 'Адреса не повинна містити параметрів запиту';
    }
    return null;
  }

  /// Parses and normalises a base URL (no trailing slash), or `null`.
  static Uri? tryParse(String input) {
    if (validate(input) != null) return null;
    final uri = Uri.parse(input.trim());
    var path = uri.path;
    while (path.endsWith('/')) {
      path = path.substring(0, path.length - 1);
    }
    return uri.replace(path: path);
  }

  static Uri _withPath(Uri base, String segment) {
    var path = base.path;
    while (path.endsWith('/')) {
      path = path.substring(0, path.length - 1);
    }
    return base.replace(path: '$path/$segment');
  }

  /// `POST` endpoint for JSON-RPC.
  static Uri rpcUri(Uri base) => _withPath(base, 'rpc');

  static Uri healthUri(Uri base) => _withPath(base, 'health');
}
