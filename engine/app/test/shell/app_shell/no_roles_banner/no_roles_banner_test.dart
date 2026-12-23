// «Користувач без жодної ролі»: a user the administrator has not yet given a
// role sees the menu of what everyone has and one strip «Вам ще не надано прав
// у цій базі…» over every screen, not a rejection on each one. The strip calls
// `access.effective.get {brief}` and goes away by itself when a role arrives
// (an `access` row of the feed).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/app_shell/no_roles_banner/no_roles_banner.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';

JsonMap _effective({List<JsonMap> roles = const [], bool all = false}) => {
  'user': {'id': olegId, 'name': 'Олег Петренко'},
  'roles': roles,
  'all': all,
  'count': roles.isEmpty && !all ? 0 : 12,
  'permissions': <JsonMap>[],
  'givenBy': <JsonMap>[],
};

Future<TestApp> _pump(WidgetTester tester, FakeRpc rpc) => pumpApp(
  tester,
  withAuth(rpc, signedIn: olegId),
  store: {
    'session.period': '2026-03',
    'auth.lastBase': baseId,
    'auth.token.$baseId': '$baseId.secret-$olegId',
  },
);

void main() {
  testWidgets('a person without roles sees the strip; a role given by the '
      'administrator takes it away', (tester) async {
    var roles = <JsonMap>[];
    final rpc = standardRpc()
      ..on('access.effective.get', (p) => _effective(roles: roles));
    final app = await _pump(tester, rpc);
    final NoRolesBannerHarness strip = app.screen.noRoles;
    final banner = strip.notice;
    expect(banner, isShown);
    expect(banner.message, NoRolesBanner.text);
    expect(banner.isStrip, isTrue);
    // The user's own, in brief: no list of permissions.
    expect(rpc.lastParams('access.effective.get'), {'brief': true});

    roles = [
      {'code': 'cashier', 'name': 'Касир'},
    ];
    app.feed.push({'entity': 'ACCESS', 'id': 'roles', 'action': 'CHANGED'});
    await app.screen.settle();
    expect(app.screen.noRoles.notice, isNotShown);
  });

  testWidgets('a person with a role, «Адміністратор» (every permission) or '
      'an answer that cannot be read: no strip', (tester) async {
    for (final answer in [
      _effective(
        roles: [
          {'code': 'cashier', 'name': 'Касир'},
        ],
      ),
      _effective(all: true),
      null,
    ]) {
      final rpc = standardRpc();
      if (answer != null) rpc.on('access.effective.get', (p) => answer);
      final app = await _pump(tester, rpc);
      expect(app.screen.noRoles.notice, isNotShown);
    }
  });
}
