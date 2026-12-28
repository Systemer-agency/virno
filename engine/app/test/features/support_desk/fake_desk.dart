// A server with «Підтримка» and a panel that only records what it was told.
import 'package:flutter/foundation.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/support_desk/desk_panel.dart';

import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/fixtures_auth.dart';

const supportPage =
    'https://support.example.com/desk/0192f000-0000-7000-8000-00000000d35c';

/// What `support.identity.get` signs for Олег.
const JsonMap olegIdentity = {
  'id': 'virno_0123456789abcdef0123456789abcdef',
  'hash': 'c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00',
  'name': 'Олег Петренко',
  'company': 'ТОВ «Приклад Трейд»',
};

/// A server where Олег is signed in ([signedIn] null: nobody). [page] is
/// `extensions.support.page`; null: the server has no support page. With
/// [reports] `false` it takes no reports itself and names [issues].
FakeRpc deskRpc({
  String? signedIn = olegId,
  Object? page = supportPage,
  bool reports = true,
}) {
  final rpc = withAuth(standardRpc(), signedIn: signedIn, network: true);
  final status = rpc.handlerOf('auth.status.get')!;
  final info = rpc.handlerOf('system.info.get')!;
  return rpc
    ..on(
      'auth.status.get',
      (p) async => {
        ...asJsonMap(await status(p)),
        if (page != null)
          'extensions': {
            'support': {'page': page},
          },
      },
    )
    ..on(
      'system.info.get',
      (p) async => {
        ...asJsonMap(await info(p)),
        if (!reports) ...{'bugReports': false, 'issuesUrl': issues},
      },
    )
    ..onValue('support.identity.get', olegIdentity);
}

const issues = 'https://virno.example.com/support';

/// What the page writes to the program.
const JsonMap readyMessage = {'source': 'supporter', 'type': 'ready'};
const JsonMap closeMessage = {'source': 'supporter', 'type': 'close'};

class FakeDeskPanel extends DeskPanel {
  FakeDeskPanel({this.embeds = true, this.starts = true});

  /// Whether a page says «ready» as soon as it is loaded.
  bool starts;

  @override
  final bool embeds;

  /// Every address loaded, in order.
  final opened = <String>[];

  /// How many times a loaded page was shown again.
  int shows = 0;
  int destroyed = 0;

  /// The page the panel offers while it says that the support is silent.
  Uri? warned;

  /// Whether it says that the support is being opened.
  bool waits = false;
  VoidCallback? _onRetry;
  DeskPanelLook? look;
  VoidCallback? _onLeft;
  ValueChanged<Object?>? _onMessage;

  @override
  bool alive = false;

  @override
  bool shown = false;

  @override
  void open(
    String address,
    DeskPanelLook look, {
    required VoidCallback onLeft,
    required ValueChanged<Object?> onMessage,
  }) {
    destroy();
    opened.add(address);
    this.look = look;
    _onLeft = onLeft;
    _onMessage = onMessage;
    alive = shown = waits = true;
    if (starts) says(readyMessage);
  }

  @override
  void show() {
    shows++;
    shown = true;
  }

  @override
  void wait() {
    waits = true;
    warned = null;
  }

  @override
  void warn(Uri page, {required VoidCallback onRetry}) {
    waits = false;
    warned = page;
    _onRetry = onRetry;
  }

  @override
  void unwarn() {
    waits = false;
    warned = null;
  }

  @override
  void paint(DeskPanelLook look) => this.look = look;

  @override
  void destroy() {
    if (alive) destroyed++;
    alive = shown = waits = false;
    warned = null;
  }

  @override
  void close() {
    shown = false;
    _onLeft!();
  }

  /// How many times something else took its place.
  int hidden = 0;

  @override
  void hide() {
    if (shown) hidden++;
    shown = false;
  }

  /// The page writes [message].
  void says(Object? message) => _onMessage!(message);

  /// «Спробувати ще раз».
  void retry() => _onRetry!();
}
