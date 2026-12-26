// What every page has at hand: the organization, its database, the month, the
// search and the buttons of the shell. A wide window has the first four at the
// head of the side panel, one under another, and the buttons on the line of the
// page's title, at the right edge of the window at every width; a narrow one has
// all of them on one bar.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/auth/auth_controller.dart';

import '../../../features/bases/bases_manager/bases_manager_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';

void main() {
  testWidgets(
    'the buttons of the shell stay at the right edge of the window at '
    'every size, on the line of the title of the page',
    (tester) async {
      final app = await pumpApp(tester, standardRpc(), pinnedMenu: true);
      final topBar = app.screen.topBar;
      // One window resized live through the sizes of the checks.
      for (final size in const [
        Size(1280, 700),
        Size(1440, 900),
        Size(1920, 1080),
        Size(2560, 1440),
        Size(1440, 900),
      ]) {
        tester.view.physicalSize = size;
        await tester.pumpAndSettle();
        final bar = topBar.rect;
        expect(bar.right, size.width, reason: '$size');
        final menu = topBar.appMenu.rect;
        expect(
          menu.right,
          closeTo(size.width - DsSpace.md, 1),
          reason: '$size',
        );
        expect(menu.center.dy, closeTo(bar.center.dy, 1), reason: '$size');
        // «Повідомити про проблему» is beside «⋮»: «Тема» and «Можливості
        // програми» are items of «⋮».
        final bug = topBar.bugReportButton.rect;
        expect(bug.right, lessThanOrEqualTo(menu.left + 1), reason: '$size');
        expect(menu.left - bug.right, lessThan(8), reason: '$size');
      }
    },
  );

  testWidgets(
    '«Тема» and «Можливості програми» are the first items of «⋮» at any width, not buttons of the bar',
    (tester) async {
      final app = await pumpApp(tester, standardRpc(), pinnedMenu: true);
      for (final size in const [Size(1280, 700), Size(1920, 1080)]) {
        tester.view.physicalSize = size;
        await tester.pumpAndSettle();
        final bar = app.shell.topBar;
        expect(
          bar.buttonNames,
          isNot(anyOf(contains('Тема'), contains('Можливості програми (F1)'))),
          reason: '$size',
        );
        final menu = await app.shell.openAppMenu();
        final labels = menu.labels;
        expect(
          labels.indexOf('Тема'),
          labels.indexOf('Можливості програми (F1)') - 1,
          reason: '$size',
        );
        expect(
          labels.indexOf('Можливості програми (F1)'),
          lessThan(labels.indexOf('Про програму')),
          reason: '$size',
        );
        await menu.keys.escape();
      }
      await app.shell.openHelp();
      expect(app.location, startsWith('/help'));
    },
  );

  testWidgets('a wide window has no bar: the organization, its base, the month '
      'and the search stand at the head of the side panel, over the sections', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), pinnedMenu: true);
    final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
    expect(bar.isInPanel, isTrue);
    expect(bar.baseButton, showsText('База: demo.db'));
    expect(bar.organization, showsText('ТОВ «Приклад Трейд»'));
    expect(bar.period, showsText('Березень 2026'));
    expect(bar.liveStatus, isShown);
    final panel = app.shell.sideNavigation.rect;
    final parts = [
      bar.organization.rect,
      bar.baseButton.rect,
      bar.period.rect,
      bar.paletteButton.rect,
      app.shell.navEntry(app.shell.sideNavigation.listed.first).rect,
      bar.liveStatus.rect,
    ];
    for (final (i, part) in parts.indexed) {
      expect(part.left, greaterThanOrEqualTo(panel.left), reason: '$i');
      expect(part.right, lessThanOrEqualTo(panel.right), reason: '$i');
      if (i > 0) {
        expect(part.top, greaterThanOrEqualTo(parts[i - 1].bottom - 1));
      }
    }
  });

  testWidgets('a narrow window has them on one bar over the page', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1040, 800),
      pinnedMenu: true,
    );
    final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
    expect(bar.isInPanel, isFalse);
    expect(bar.organization, showsText('ТОВ «Приклад Трейд»'));
    expect(bar.period, showsText('Березень 2026'));
    expect(bar.liveStatus, isShown);
    expect(bar.organization.rect.left, lessThan(bar.period.rect.left));
    expect(bar.period.rect.right, lessThan(bar.appMenu.rect.left));
  });

  group('«Чекаємо на завершення операції іншого користувача…»', () {
    const busy = RpcException(
      code: 1009,
      message: 'База зайнята іншою операцією. Спробуйте ще раз',
      data: {'kind': 'BUSY', 'retryAfterMs': 1000},
    );
    RpcRetryState waiting(String id, String method, int attempt) =>
        RpcRetryState.waiting(
          requestId: id,
          method: method,
          attempt: attempt,
          wait: const Duration(seconds: 1),
          cause: busy,
        );
    RpcRetryState done(String id, String method) => RpcRetryState.done(
      requestId: id,
      method: method,
      attempt: 2,
      failed: false,
    );

    testWidgets('a call repeated after 1009 for over 2 s says the user waits '
        'for another operation; its end hides it', (tester) async {
      final rpc = standardRpc();
      final app = await pumpApp(tester, rpc, pinnedMenu: true);
      final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
      expect(bar.waitingNotice, isNotShown);

      rpc.tellRetry(waiting('r1', 'doc.post', 1));
      await tester.pump(const Duration(seconds: 1));
      expect(bar.waitingNotice, isNotShown, reason: 'a short wait: no word');
      rpc.tellRetry(waiting('r1', 'doc.post', 2));
      await tester.pump(const Duration(milliseconds: 1100));
      expect(bar.waitingNotice, isShown);
      expect(
        bar.waitingNotice.label,
        'Чекаємо на завершення операції іншого користувача…',
      );
      expect(
        bar.waitingNotice.tooltip,
        contains('щойно база звільниться: програма повторює його сама'),
      );
      // A narrow window says the same on its bar.
      tester.view.physicalSize = const Size(1000, 800);
      await tester.pumpAndSettle();
      expect(bar.isInPanel, isFalse);
      expect(bar.waitingNotice, isShown);
      tester.view.physicalSize = const Size(1280, 700);
      await tester.pumpAndSettle();

      rpc.tellRetry(done('r1', 'doc.post'));
      await tester.pumpAndSettle();
      expect(bar.waitingNotice, isNotShown);
    });

    testWidgets('a repeat that ends within 2 s, a lost connection and the poll '
        'say nothing', (tester) async {
      final rpc = standardRpc();
      final app = await pumpApp(tester, rpc, pinnedMenu: true);
      final TopBarHarness bar = app.screen.first(TopBarHarness.kind);

      rpc.tellRetry(waiting('r1', 'doc.save', 1));
      await tester.pump(const Duration(milliseconds: 500));
      rpc.tellRetry(done('r1', 'doc.save'));
      await tester.pump(const Duration(seconds: 3));
      expect(bar.waitingNotice, isNotShown);

      rpc.tellRetry(
        RpcRetryState.waiting(
          requestId: 'r2',
          method: 'doc.list',
          attempt: 1,
          wait: const Duration(milliseconds: 500),
          cause: const RpcException(code: RpcErrorCode.network, message: '—'),
        ),
      );
      rpc.tellRetry(waiting('r3', 'changes.since', 1));
      await tester.pump(const Duration(seconds: 3));
      expect(bar.waitingNotice, isNotShown);
    });

    testWidgets('two waiting calls: the notice stays until both end', (
      tester,
    ) async {
      final rpc = standardRpc();
      final app = await pumpApp(tester, rpc, pinnedMenu: true);
      final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
      rpc
        ..tellRetry(waiting('r1', 'doc.post', 1))
        ..tellRetry(waiting('r2', 'catalog.save', 1));
      await tester.pump(const Duration(seconds: 2));
      expect(bar.waitingNotice, isShown);
      rpc.tellRetry(done('r1', 'doc.post'));
      await tester.pumpAndSettle();
      expect(bar.waitingNotice, isShown);
      rpc.tellRetry(done('r2', 'catalog.save'));
      await tester.pumpAndSettle();
      expect(bar.waitingNotice, isNotShown);
    });
  });

  group('«База оновлюється після оновлення програми…»', () {
    const upgrading = RpcException(
      code: 1009,
      message: 'База оновлюється після оновлення програми',
      data: {'kind': 'UPGRADING', 'retryAfterMs': 3000},
    );

    testWidgets('a call repeated while its base is upgraded says so at once '
        'instead of the wait for another user; its end hides it', (
      tester,
    ) async {
      final rpc = standardRpc();
      final app = await pumpApp(tester, rpc, pinnedMenu: true);
      final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
      expect(bar.upgradeNotice, isNotShown);
      rpc.tellRetry(
        const RpcRetryState.waiting(
          requestId: 'u1',
          method: 'closing.month.list',
          attempt: 1,
          wait: Duration(seconds: 3),
          cause: upgrading,
        ),
      );
      await tester.pump(const Duration(milliseconds: 100));
      expect(bar.upgradeNotice, isShown);
      expect(
        bar.upgradeNotice.label,
        'База оновлюється після оновлення програми…',
      );
      await tester.pump(const Duration(seconds: 3));
      expect(bar.waitingNotice, isNotShown, reason: 'one notice, not two');
      rpc.tellRetry(
        const RpcRetryState.done(
          requestId: 'u1',
          method: 'closing.month.list',
          attempt: 4,
          failed: false,
        ),
      );
      await tester.pumpAndSettle();
      expect(bar.upgradeNotice, isNotShown);
    });
  });

  // The program has no «Бази»; the database button says which database is open
  // and offers «Ця база» and «Вийти й обрати іншу базу».
  testWidgets('the menu of the base: its name and «Ця база»; without a login '
      'nothing to leave', (tester) async {
    final app = await pumpApp(tester, standardRpc(), pinnedMenu: true);
    final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
    expect(bar.baseButton.tooltip, 'База: demo.db');
    final menu = await bar.openBaseMenu();
    expect(menu.extraIds, ['base-menu-name', 'base-menu-admin']);
    expect(menu, showsText('Відкрита база: «demo.db»'));
    await menu.chooseExtra('base-menu-admin');
    expect(app.location, '/admin/base');
  });

  testWidgets('«Вийти й обрати іншу базу» ends the session and opens the list '
      'of the bases of the login screen', (tester) async {
    final rpc = withAuth(standardRpc(), signedIn: annaId);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$annaId',
      },
      pinnedMenu: true,
    );
    final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
    final menu = await bar.openBaseMenu();
    expect(menu.extraIds, [
      'base-menu-name',
      'base-menu-admin',
      'base-menu-leave',
    ]);
    await menu.chooseExtra('base-menu-leave');
    expect(rpc.count('auth.logout'), 1);
    expect(app.location, startsWith('/login'));
    final list = app.harness(BasesManagerHarness.kind);
    expect(list.currentMark(baseId), isShown);
  });
}
