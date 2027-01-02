// Shell strips appear and disappear smoothly, like the banners over a form: the
// strip folds away over `DsDuration.bannerOut` and the top bar under it moves
// up over several frames instead of jumping; with system animations off it
// disappears immediately. The three shell strips (`ClientUpdateBanner`,
// `NoRolesBanner`, `DemoFillBanner`) use the same `DsAppear`; this one is
// driven by the change feed.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';

JsonMap _effective(List<JsonMap> roles) => {
  'user': {'id': olegId, 'name': 'Олег Петренко'},
  'roles': roles,
  'all': false,
  'count': roles.isEmpty ? 0 : 12,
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
  testWidgets('a role given folds the strip away through the frames; the '
      'top bar moves up with it', (tester) async {
    var roles = <JsonMap>[];
    final rpc = standardRpc()
      ..on('access.effective.get', (p) => _effective(roles));
    final app = await _pump(tester, rpc);
    final strip = app.screen.noRoles;
    expect(strip.notice, isShown);
    final page = app.shell.pageRect.top;
    final barTop = app.shell.topBar.rect.top;
    expect(barTop, greaterThan(page), reason: 'the strip is over the bar');

    roles = [
      {'code': 'cashier', 'name': 'Касир'},
    ];
    app.feed.push({'entity': 'ACCESS', 'id': 'roles', 'action': 'CHANGED'});
    // The server's response arrives, then the strip starts to leave.
    for (var i = 0; i < 10 && !strip.appear.isMoving; i++) {
      await tester.pump(const Duration(milliseconds: 16));
    }
    expect(strip.appear.isMoving, isTrue);
    await tester.pump(DsDuration.bannerOut ~/ 2);
    final mid = app.shell.topBar.rect.top;
    expect(strip.appear.presence, inExclusiveRange(0, 1));
    expect(mid, inExclusiveRange(page, barTop));
    expect(strip.appear.takesTaps, isFalse, reason: 'it is going away');

    await tester.pumpAndSettle();
    expect(strip.notice, isNotShown);
    expect(app.shell.topBar.rect.top, app.shell.pageRect.top);
  });

  testWidgets('without the animations of the system the strip goes at once', (
    tester,
  ) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    var roles = <JsonMap>[];
    final rpc = standardRpc()
      ..on('access.effective.get', (p) => _effective(roles));
    final app = await _pump(tester, rpc);
    final strip = app.screen.noRoles;
    expect(strip.notice, isShown);

    roles = [
      {'code': 'cashier', 'name': 'Касир'},
    ];
    app.feed.push({'entity': 'ACCESS', 'id': 'roles', 'action': 'CHANGED'});
    for (var i = 0; i < 10 && strip.notice.exists; i++) {
      await tester.pump(const Duration(milliseconds: 16));
      expect(strip.appear.isMoving, isFalse);
    }
    expect(strip.notice, isNotShown);
    expect(app.shell.topBar.rect.top, app.shell.pageRect.top);
  });
}
