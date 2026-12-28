/// «Підтримка»: the support page of a hosted server, opened for the signed-in
/// person.
///
/// Only a server that names its page (`auth.status.get` →
/// `extensions.support.page`) has it; any other build shows no trace of it and
/// contacts nobody.
library;

import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/diagnostics/client_diagnostics.dart';
import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/theme/theme_variant.dart';
import '../../core/ui/error_view/error_view.dart';
import '../../core/ui/url_opener.dart';
import '../auth/auth_controller.dart';
import 'desk_address.dart';
import 'desk_panel.dart';

/// The support page of this server for the person signed in now; `null` if the
/// server has none or nobody is signed in (there is nobody to sign for).
final supportPageProvider = Provider<Uri?>((ref) {
  final auth = ref.watch(authProvider);
  return auth.signedIn ? supportPageOf(auth.status) : null;
});

/// The support of this window, made when somebody opens it for the first time.
///
/// It must hear the end of the session with no screen watching it: the shell is
/// gone by then. A provider nobody watches is paused with its `ref.listen`, so
/// it listens through the container. The root of the app does not watch it
/// instead: that would start the login check before the login screen is there to
/// hear of its result.
final supportDeskProvider = Provider<SupportDesk>((ref) {
  final desk = SupportDesk._(ref, ref.read(deskPanelProvider));
  final session = ref.container.listen(
    authProvider.select(
      (a) => a.signedIn ? (a.session?.base.id, a.user?.id) : null,
    ),
    (_, _) => desk._leave(),
  );
  final theme = ref.container.listen(
    themeVariantProvider,
    (_, theme) => desk._panel.paint(DeskPanelLook.of(theme.spec)),
  );
  FocusManager.instance.addListener(desk._onFocus);
  desk._onFocus();
  ref.onDispose(() {
    session.close();
    theme.close();
    FocusManager.instance.removeListener(desk._onFocus);
    desk._leave();
  });
  return desk;
});

/// How long the server may take to sign the person (the client repeats a lost
/// call meanwhile). Later its answer opens nothing: whoever came to report a
/// broken server must not wait for that server. Under the five seconds after a
/// click in which a browser still lets the program open a tab.
const supportIdentityLimit = Duration(seconds: 4);

/// How long the page may take to say that it has started. Later the panel says
/// that the support does not answer and what else one can do: a frame tells the
/// program nothing of an address that is down or blocked.
const supportStartLimit = Duration(seconds: 8);

class SupportDesk {
  SupportDesk._(this._ref, this._panel);

  final Ref _ref;
  final DeskPanel _panel;

  /// The page has started: something may be typed there, so it is never loaded
  /// again in this session.
  bool _ready = false;

  /// Runs while the page is loading, up to [supportStartLimit].
  Timer? _late;

  /// Grows when the person or the base changes: a late answer for the previous
  /// one opens nothing.
  int _session = 0;
  bool _opening = false;

  /// The last widget that had the keyboard: it gets it back from the panel.
  FocusNode? _worked;

  /// Shows the desk to the signed-in person. The page is loaded once per
  /// session, for the identity the server signs at that moment; later it is
  /// only shown again, unless it never started: then it is loaded anew. Without
  /// a panel (the native build) the browser opens it.
  ///
  /// If it cannot be opened, the person reads why and the address of the page
  /// without a signature, or [onFailed] runs instead of that message. Nothing
  /// happens if the person or the base is another one by then.
  Future<void> open(
    BuildContext context, {
    Future<void> Function()? onFailed,
  }) async {
    final page = _ref.read(supportPageProvider);
    if (page == null || _opening) return;
    final loading = _panel.shown && (_late?.isActive ?? false);
    if (_ready || loading) {
      _panel.show();
      return;
    }
    await _load(
      page,
      failed: (e) async {
        if (onFailed != null) {
          await onFailed();
        } else if (context.mounted) {
          showErrorSnack(context, UserError(_failure(e, page)));
        }
      },
    );
  }

  /// «Спробувати ще раз» of the panel. If the server does not sign now either,
  /// the same words come back.
  Future<void> _retry() async {
    final page = _ref.read(supportPageProvider);
    if (page == null || _opening || _ready) return;
    _panel.wait();
    await _load(page, failed: (_) async => _warn(page));
  }

  /// Asks the server to sign the person and opens [page] for them; [failed]
  /// runs if that does not work and the page is not there meanwhile.
  Future<void> _load(
    Uri page, {
    required Future<void> Function(Object error) failed,
  }) async {
    final session = _session;
    _opening = true;
    try {
      final who = SupportIdentity.fromJson(
        asJsonMap(
          await _ref
              .read(rpcProvider)
              .call('support.identity.get')
              .timeout(
                supportIdentityLimit,
                onTimeout: () =>
                    throw const UserError('Сервер не відповів вчасно.'),
              ),
        ),
      );
      if (session != _session) return;
      if (_ready) return _panel.show();
      final look = DeskPanelLook.of(_ref.read(themeVariantProvider).spec);
      final address = supportAddress(page, who, dark: look.dark);
      if (_panel.embeds) {
        _late?.cancel();
        _late = Timer(supportStartLimit, () => _warn(page));
        _panel.open(address, look, onLeft: _giveBack, onMessage: _onMessage);
      } else if (!await _ref.read(urlOpenerProvider)(address)) {
        throw const UserError('Не вдалося відкрити підтримку в браузері.');
      }
    } on Object catch (e) {
      if (session != _session) return;
      ClientDiagnostics.instance.recordError(
        'support',
        errorDiagnosticsText(e),
      );
      if (_ready) return _panel.show();
      await failed(e);
    } finally {
      if (session == _session) _opening = false;
    }
  }

  /// What the page says ([DeskPanel.open]).
  void _onMessage(Object? message) {
    if (isSupportReady(message)) {
      _ready = true;
      _late?.cancel();
      _panel
        ..unwarn()
        // A theme chosen while it loaded has not reached it.
        ..paint(DeskPanelLook.of(_ref.read(themeVariantProvider).spec));
    } else if (isSupportClose(message) && _panel.shown) {
      _panel.close();
    }
  }

  void _warn(Uri page) => _panel.warn(page, onRetry: () => unawaited(_retry()));

  /// [error] for the person, with the address of [page] to write to instead: the
  /// plain one, for the other is signed for them.
  static String _failure(Object error, Uri page) {
    final text = errorSnackText(error);
    final dot = text.endsWith('.') ? '' : '.';
    return '$text$dot Сторінка підтримки: $page';
  }

  /// The person or the base is another one now, or nobody is signed in: the
  /// talk goes with the session it belongs to.
  void _leave() {
    _session++;
    _opening = false;
    _ready = false;
    _late?.cancel();
    _panel.destroy();
  }

  void _onFocus() {
    final now = FocusManager.instance.primaryFocus;
    // A scope has the focus only while the keyboard is outside the view.
    if (now != null && now is! FocusScopeNode) _worked = now;
  }

  void _giveBack() {
    final node = _worked;
    if (node == null) return;
    // A dialog may have kept the framework's focus on its field while the
    // browser's was in the panel: only a field that gets the focus anew asks
    // the browser for it.
    if (node.hasPrimaryFocus) node.unfocus();
    Timer.run(() {
      if (node.context?.mounted ?? false) node.requestFocus();
    });
  }
}
