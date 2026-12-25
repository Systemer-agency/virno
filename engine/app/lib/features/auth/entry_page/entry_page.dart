// The server's own entry page: a server may say that people sign in on a page
// of its address (`auth.status.get` → `extensions.<code>.entryPage`, a path)
// instead of the login screen. That page opens the session with the server's
// methods, leaves the answer of the login for the client in the session storage
// of the tab ([handedSessionKey]) and opens the client. A client without a
// session goes to that page. The client knows nothing else of it: who may enter
// and how is the business of the server.
//
// Only for the web client on the page of its own server: the desktop window has
// no page to go to and shows its login screen.
import 'dart:async';
import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/config/server_config.dart';
import '../../../core/json.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../auth_controller.dart';
import '../auth_models.dart';
import '../auth_slots.dart';
import 'entry_browser.dart';

/// The key of the session storage under which the entry page leaves the answer
/// of the login (`{token, session, metaHash?}`).
const handedSessionKey = 'virno.session';

/// The browser of the page; tests give their own.
final entryBrowserProvider = Provider<EntryBrowser>(
  (ref) => const PageEntryBrowser(),
);

/// Whether this client is the page of its server: the embedded web client.
final entryPageShownProvider = Provider<bool>((ref) => ServerConfig.embedded);

/// The way into the program on the server of a status, or `null` for the login
/// screen: an entry of a module, otherwise the entry page of the server.
final loginEntryProvider = Provider<AuthEntry? Function(AuthStatus)>((ref) {
  final modules = ref.watch(clientModulesProvider);
  final page = ref.watch(entryPageShownProvider) ? pageEntry : null;
  return (status) => entryOf(modules, status, page: page);
});

/// The entry page the server of [status] names, or `null`. Only a path of the
/// same address counts, so a server cannot send people elsewhere.
String? entryPageOf(AuthStatus status) {
  for (final extension in status.extensions.values) {
    if (extension['entryPage'] case final String page
        when RegExp(r'^/(?![/\\])[A-Za-z0-9/_-]*$').hasMatch(page)) {
      return page;
    }
  }
  return null;
}

/// The way into the program through the entry page.
final AuthEntry pageEntry = AuthEntry(
  id: 'entry_page',
  serves: (status) => entryPageOf(status) != null,
  start: (call) {
    final handed = call.ended == null
        ? _session(call.ref.read(entryBrowserProvider).take(handedSessionKey))
        : null;
    if (handed != null) return AuthEntryOpen(() async => handed);
    return call.holding ? const AuthEntryKeep() : const AuthEntryScreen();
  },
  screen: (context, auth) => EntryPageRedirect(
    page: entryPageOf(auth.status!) ?? '/',
    ended: auth.message != null,
  ),
);

AuthSession? _session(String? stored) {
  if (stored == null) return null;
  try {
    final session = AuthSession.fromJson(asJsonMap(jsonDecode(stored)));
    return session.token.isEmpty ? null : session;
  } on Object {
    // Not an answer of a login: the page is asked again.
    return null;
  }
}

/// Takes the person to the entry page: at once, and by a button if the browser
/// did not go.
class EntryPageRedirect extends ConsumerStatefulWidget {
  const EntryPageRedirect({super.key, required this.page, this.ended = false});

  final String page;

  /// The session ended by itself (`?ended`: the page says so), not by «Вийти»
  /// and not because there was none (`?out`).
  final bool ended;

  @override
  ConsumerState<EntryPageRedirect> createState() => _EntryPageRedirectState();
}

class _EntryPageRedirectState extends ConsumerState<EntryPageRedirect> {
  void _go() => ref
      .read(entryBrowserProvider)
      .open('${widget.page}?${widget.ended ? 'ended' : 'out'}');

  @override
  void initState() {
    super.initState();
    scheduleMicrotask(() {
      if (mounted) _go();
    });
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    key: const Key('entry-page'),
    body: Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          const LoadingIndicator(label: 'Відкриваємо сторінку входу…'),
          TextButton(onPressed: _go, child: const Text('Перейти до входу')),
        ],
      ),
    ),
  );
}

/// The login screen [child], unless the server has an entry page of its own:
/// the address `/login` leads there too.
class EntryPageOr extends ConsumerWidget {
  const EntryPageOr({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final auth = ref.watch(authProvider);
    final page = switch (auth.status) {
      final status? when ref.watch(entryPageShownProvider) => entryPageOf(
        status,
      ),
      _ => null,
    };
    if (page == null || auth.phase != AuthPhase.signedOut) return child;
    return EntryPageRedirect(page: page, ended: auth.message != null);
  }
}
