// Tests the head and the foot of the side panel of a wide window: whose books
// are open, the month and the search over the sections; who works here under
// them. In a low window the sections draw together, so all of them are in view
// without scrolling.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/auth/auth_controller.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import 'side_panel_harness.dart';

void main() {
  testWidgets('the search of the panel opens the palette', (tester) async {
    final app = await pumpApp(tester, standardRpc(), pinnedMenu: true);
    final head = app.screen.first(SidePanelHeadHarness.kind);
    expect(head.hasPeriod, isTrue);
    expect(head.search.label, contains('Пошук і команди'));
    await head.search.tap();
    expect(app.shell.palette, isShown);
  });

  testWidgets('a base without an organization has no sections, so no panel '
      'either: the bar has the search, and no month to choose', (tester) async {
    final rpc = standardRpc();
    final catalogList = rpc.handlerOf('catalog.list')!;
    rpc.on(
      'catalog.list',
      (p) => p['type'] == 'organization' ? page([]) : catalogList(p),
    );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/admin/base',
      pinnedMenu: true,
    );
    expect(app.screen.first(SidePanelHeadHarness.kind), isNotShown);
    final bar = app.screen.first(TopBarHarness.kind);
    expect(bar.isInPanel, isFalse);
    expect(bar.paletteButton, isShown);
    expect(app.screen.periodButton, isNotShown);
  });

  testWidgets('the foot tells who works here and the link with the server', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      withAuth(standardRpc(), signedIn: annaId),
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$annaId',
      },
      pinnedMenu: true,
    );
    final foot = app.screen.first(SidePanelFootHarness.kind);
    expect(foot.user, isShown);
    expect(foot.liveStatus, isShown);
    final panel = app.shell.sideNavigation.rect;
    expect(foot.rect.bottom, panel.bottom);
    expect(foot.rect.width, closeTo(panel.width, 1));
  });

  testWidgets(
    'a call that waits for the database is told in full over the foot, '
    'inside the panel',
    (tester) async {
      final rpc = standardRpc();
      final app = await pumpApp(
        tester,
        rpc,
        window: const Size(1280, 700),
        pinnedMenu: true,
      );
      final foot = app.screen.first(SidePanelFootHarness.kind);
      final before = foot.rect;
      for (var attempt = 1; attempt <= 2; attempt++) {
        rpc.tellRetry(
          RpcRetryState.waiting(
            requestId: 'r1',
            method: 'doc.post',
            attempt: attempt,
            wait: const Duration(seconds: 1),
            cause: const RpcException(
              code: 1009,
              message: 'База зайнята іншою операцією. Спробуйте ще раз',
              data: {'kind': 'BUSY', 'retryAfterMs': 1000},
            ),
          ),
        );
        await tester.pump(const Duration(milliseconds: 1100));
      }
      final notice = foot.first(WaitingNoticeHarness.kind);
      expect(
        notice.label,
        'Чекаємо на завершення операції іншого користувача…',
      );
      expect(foot.rect.bottom, before.bottom);
      expect(notice.rect.bottom, lessThanOrEqualTo(foot.liveStatus.rect.top));
      expect(
        notice.rect.right,
        lessThanOrEqualTo(app.shell.sideNavigation.rect.right),
      );
    },
  );

  testWidgets('the strip of icons has «Вийти» in sight at its bottom', (
    tester,
  ) async {
    final rpc = withAuth(standardRpc(), signedIn: annaId);
    final app = await pumpApp(
      tester,
      rpc,
      window: const Size(1024, 700),
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$annaId',
      },
      pinnedMenu: true,
    );
    final SidePanelExitHarness foot = app.screen.first(
      SidePanelExitHarness.kind,
    );
    expect(foot.tooltip, startsWith('Вийти: '));
    final exit = foot.button;
    final strip = app.shell.sideNavigation.rect;
    expect(exit, showsText('Вийти'));
    expect(exit.rect.bottom, strip.bottom);
    expect(exit.rect.width, closeTo(strip.width, 1));
    await exit.tap();
    expect(rpc.count('auth.logout'), 1);
    expect(app.location, startsWith('/login'));
  });

  testWidgets('no session, no «Вийти» in the strip', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1024, 700),
      pinnedMenu: true,
    );
    expect(app.shell.sideNavigation, isShown);
    expect(app.shell.railLogout, isNotShown);
  });

  testWidgets('a laptop: every section is in view without scrolling, and a '
      'taller window gives the entries more room', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1280, 700),
      pinnedMenu: true,
    );
    final shell = app.shell;
    final foot = app.screen.first(SidePanelFootHarness.kind);
    double heightOf(String code) => shell.navEntry(code).size.height;
    final low = heightOf(shell.sections.first);
    for (final code in shell.sections) {
      final entry = shell.navEntry(code).rect;
      expect(entry.bottom, lessThanOrEqualTo(foot.rect.top), reason: code);
      expect(entry.height, greaterThanOrEqualTo(24), reason: code);
    }
    tester.view.physicalSize = const Size(1280, 1000);
    await tester.pumpAndSettle();
    expect(heightOf(shell.sections.first), greaterThanOrEqualTo(low));
  });
}
