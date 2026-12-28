// «Підтримка»: the item of the `⋮` menu, the panel of the signed-in person, and
// what happens to it when the session ends or the base changes.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/theme/theme_variant.dart';
import 'package:oblik/core/ui/url_opener.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/features/auth/auth_models.dart';
import 'package:oblik/features/bug_report/bug_report_scope.dart';
import 'package:oblik/features/helper/helper_contributions.dart';
import 'package:oblik/features/support_desk/desk.dart';
import 'package:oblik/features/support_desk/desk_panel.dart';
import 'package:oblik/features/support_desk/desk_panel_io.dart' as native;

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures_auth.dart';
import '../../support/test_app.dart';
import '../bug_report/bug_report_dialog/bug_report_dialog_harness.dart';
import 'fake_desk.dart';

const _key = Key('app-menu-support');
const _identity = 'support.identity.get';
const _broken = 'Сервер тимчасово недоступний';

Future<TestApp> _pump(
  WidgetTester tester,
  FakeRpc rpc,
  FakeDeskPanel panel, {
  Size window = const Size(1600, 1000),
  List<String>? browser,
  bool browserOpens = true,
}) => pumpApp(
  tester,
  rpc,
  location: '/catalogs',
  window: window,
  overrides: [
    deskPanelProvider.overrideWithValue(panel),
    screenshotTakerProvider.overrideWithValue(() async => null),
    urlOpenerProvider.overrideWithValue((url) async {
      browser?.add(url);
      return browserOpens;
    }),
  ],
);

extension on TestApp {
  Future<void> openSupport() async => (await shell.openAppMenu()).choose(_key);
}

/// The session of Олег in another base, as `infobase.create` returns it.
AuthSession _otherBase() => AuthSession.fromJson({
  'token': 'other-1a2b.secret',
  'session': {
    ...sessionJson(olegId, 'Олег Петренко'),
    'base': {'id': 'other-1a2b', 'name': 'ФОП Приклад'},
  },
});

void main() {
  group('the item of the menu', () {
    testWidgets('a server without a support page: no item', (tester) async {
      final app = await _pump(tester, deskRpc(page: null), FakeDeskPanel());
      final menu = await app.shell.openAppMenu();
      expect(menu.labels, contains('Налаштування'));
      expect(menu.labels, isNot(contains(supportTitle)));
    });

    testWidgets('a page that is not https: no item', (tester) async {
      final app = await _pump(
        tester,
        deskRpc(page: 'http://support.example.com/desk/1'),
        FakeDeskPanel(),
      );
      final menu = await app.shell.openAppMenu();
      expect(menu.labels, isNot(contains(supportTitle)));
    });

    testWidgets('a server without users: nobody to sign for, no item', (
      tester,
    ) async {
      final rpc = deskRpc(signedIn: null);
      final status = rpc.handlerOf('auth.status.get')!;
      rpc.on(
        'auth.status.get',
        (p) async => {...asJsonMap(await status(p)), 'mode': 'optional'},
      );
      final app = await _pump(tester, rpc, FakeDeskPanel());
      final menu = await app.shell.openAppMenu();
      expect(menu.labels, isNot(contains(supportTitle)));
    });

    for (final (name, window) in [
      ('a desktop', const Size(1600, 1000)),
      ('a phone', WindowSize.phone),
    ]) {
      testWidgets('$name: the item opens the page for the signed-in person', (
        tester,
      ) async {
        final panel = FakeDeskPanel();
        final rpc = deskRpc();
        final app = await _pump(tester, rpc, panel, window: window);
        expect(rpc.count(_identity), 0, reason: 'asked only on opening');
        final menu = await app.shell.openAppMenu();
        final labels = menu.labels;
        final help = labels.indexWhere(
          (l) => l.startsWith('Можливості програми'),
        );
        expect(labels.indexOf(supportTitle), help + 1, reason: '$labels');
        await menu.choose(_key);
        final uri = Uri.parse(panel.opened.single);
        expect('${uri.removeFragment()}', supportPage);
        expect(Uri.splitQueryString(uri.fragment), {
          'uid': olegIdentity['id'],
          'hash': olegIdentity['hash'],
          'name': 'Олег Петренко (ТОВ «Приклад Трейд»)',
          'embed': '1',
          'theme': panel.look!.dark ? 'dark' : 'light',
        });
      });
    }
  });

  group('the panel', () {
    testWidgets('opened again: the same page, no new signature', (
      tester,
    ) async {
      final panel = FakeDeskPanel();
      final rpc = deskRpc();
      final app = await _pump(tester, rpc, panel);
      await app.openSupport();
      panel.close();
      await app.openSupport();
      expect(panel.opened, hasLength(1));
      expect(panel.shows, 1);
      expect(rpc.count(_identity), 1);
    });

    testWidgets('closed: the keyboard returns to where the person worked', (
      tester,
    ) async {
      final panel = FakeDeskPanel();
      final app = await _pump(tester, deskRpc(), panel);
      await app.openSupport();
      final worked = FocusManager.instance.primaryFocus;
      expect(worked, isNot(isA<FocusScopeNode>()));
      // The engine parks the focus when the DOM focus leaves the view.
      FocusManager.instance.rootScope.requestScopeFocus();
      await tester.pump();
      expect(FocusManager.instance.primaryFocus, isNot(worked));
      panel.close();
      await tester.pumpAndSettle(const Duration(milliseconds: 10));
      expect(FocusManager.instance.primaryFocus, worked);
    });

    testWidgets(
      'the page asks to close: as «Закрити підтримку», and only once',
      (tester) async {
        final panel = FakeDeskPanel();
        final app = await _pump(tester, deskRpc(), panel);
        await app.openSupport();
        final worked = FocusManager.instance.primaryFocus;
        FocusManager.instance.rootScope.requestScopeFocus();
        await tester.pump();
        panel.says(closeMessage);
        await tester.pumpAndSettle(const Duration(milliseconds: 10));
        expect(panel.shown, isFalse);
        expect(panel.alive, isTrue, reason: 'the talk goes on');
        expect(FocusManager.instance.primaryFocus, worked);

        // Hidden already: the keyboard is not taken from where it is now.
        FocusManager.instance.rootScope.requestScopeFocus();
        await tester.pump();
        panel.says(closeMessage);
        await tester.pumpAndSettle(const Duration(milliseconds: 10));
        expect(FocusManager.instance.primaryFocus, isNot(worked));
      },
    );

    testWidgets('a page that starts is told the theme chosen meanwhile', (
      tester,
    ) async {
      final panel = FakeDeskPanel(starts: false);
      final app = await _pump(tester, deskRpc(), panel);
      await app.openSupport();
      await app.container
          .read(themeVariantProvider.notifier)
          .set(AppThemeVariant.evening);
      panel
        ..look = null
        ..says(readyMessage);
      expect(panel.look!.dark, isTrue);
    });

    testWidgets('follows the theme: dark for «Темна», light for the rest', (
      tester,
    ) async {
      final panel = FakeDeskPanel();
      final app = await _pump(tester, deskRpc(), panel);
      final themes = app.container.read(themeVariantProvider.notifier);
      await app.openSupport();
      for (final theme in AppThemeVariant.values) {
        await themes.set(theme);
        await tester.pumpAndSettle();
        expect(
          panel.look!.dark,
          theme == AppThemeVariant.evening,
          reason: theme.name,
        );
      }
      expect(panel.opened, hasLength(1), reason: 'the talk is not reloaded');
    });
  });

  group('beside «Помічник», which has the same edge of the window', () {
    testWidgets('its key takes the desk away and shows the helper', (
      tester,
    ) async {
      final panel = FakeDeskPanel();
      final app = await _pump(tester, deskRpc(), panel);
      await app.openSupport();
      await app.screen.keys.activator(helperKey);
      expect(panel.shown, isFalse);
      expect(panel.alive, isTrue, reason: 'the talk goes on');
      expect(app.shell.docks.shownDock, 'helper');
    });

    testWidgets('open under the desk, it is brought back, not closed', (
      tester,
    ) async {
      final panel = FakeDeskPanel();
      final app = await _pump(tester, deskRpc(), panel);
      await app.screen.keys.activator(helperKey);
      await app.openSupport();
      expect(app.shell.docks.shownDock, 'helper');
      await app.screen.keys.activator(helperKey);
      expect(panel.shown, isFalse);
      expect(app.shell.docks.shownDock, 'helper');
      await app.screen.keys.activator(helperKey);
      expect(app.shell.docks.shownDock, isNull);
    });
  });

  group('a page that does not start', () {
    testWidgets('after a while the panel says so, with the address without a '
        'signature; «Спробувати ще раз» loads it for a fresh one', (
      tester,
    ) async {
      final panel = FakeDeskPanel(starts: false);
      final rpc = deskRpc();
      final app = await _pump(tester, rpc, panel);
      await app.openSupport();
      final early = supportStartLimit - const Duration(seconds: 1);
      await tester.pump(early);
      expect(panel.warned, isNull);
      expect(panel.waits, isTrue, reason: 'the panel is not blank meanwhile');
      await tester.pump(const Duration(seconds: 1));
      expect('${panel.warned}', supportPage);

      rpc.onValue(_identity, {...olegIdentity, 'hash': 'f1' * 32});
      panel.retry();
      expect(panel.warned, isNull, reason: 'something happens at once');
      expect(panel.waits, isTrue);
      await tester.pump();
      expect(rpc.count(_identity), 2);
      expect(panel.opened, hasLength(2));
      expect(panel.opened.last, contains('hash=${'f1' * 32}'));

      // The new page has its own time, and may be silent as well.
      await tester.pump(early);
      expect(panel.warned, isNull);
      await tester.pump(const Duration(seconds: 1));
      expect('${panel.warned}', supportPage);
    });

    testWidgets('a server that does not sign again: the same words come back', (
      tester,
    ) async {
      final panel = FakeDeskPanel(starts: false);
      final rpc = deskRpc();
      final app = await _pump(tester, rpc, panel);
      await app.openSupport();
      await tester.pump(supportStartLimit);
      rpc.onError(
        _identity,
        const RpcException(code: RpcErrorCode.timeout, message: _broken),
      );
      panel.retry();
      await tester.pump();
      expect('${panel.warned}', supportPage);
      expect(panel.opened, hasLength(1));

      rpc.onValue(_identity, olegIdentity);
      panel
        ..starts = true
        ..retry();
      await tester.pump();
      expect(panel.opened, hasLength(2));
      expect(panel.warned, isNull);
    });

    testWidgets('one that starts late takes the words away and is not loaded '
        'again', (tester) async {
      final panel = FakeDeskPanel(starts: false);
      final rpc = deskRpc();
      final app = await _pump(tester, rpc, panel);
      await app.openSupport();
      await tester.pump(supportStartLimit);
      panel.says(readyMessage);
      expect(panel.warned, isNull);
      panel.close();
      await app.openSupport();
      expect(panel.shows, 1);
      expect(panel.opened, hasLength(1));
      expect(rpc.count(_identity), 1);
    });

    testWidgets('one that starts while the server signs anew stays', (
      tester,
    ) async {
      final panel = FakeDeskPanel(starts: false);
      final late = Completer<JsonMap>();
      final rpc = deskRpc();
      final app = await _pump(tester, rpc, panel);
      await app.openSupport();
      await tester.pump(supportStartLimit);
      rpc.on(_identity, (_) => late.future);
      panel
        ..retry()
        ..says(readyMessage);
      late.complete(olegIdentity);
      await tester.pump();
      expect(panel.opened, hasLength(1));
      expect(panel.shown, isTrue);
      expect(panel.warned, isNull);
    });

    testWidgets('closed and opened again: loaded anew, not the dead page', (
      tester,
    ) async {
      final panel = FakeDeskPanel(starts: false);
      final rpc = deskRpc();
      final app = await _pump(tester, rpc, panel);
      await app.openSupport();
      panel
        ..close()
        ..starts = true;
      await app.openSupport();
      expect(panel.opened, hasLength(2));
      expect(rpc.count(_identity), 2);
      expect(panel.shows, 0);
      await tester.pump(supportStartLimit);
      expect(panel.warned, isNull);
    });

    testWidgets('pressed again while it is loading: it goes on loading', (
      tester,
    ) async {
      final panel = FakeDeskPanel(starts: false);
      final app = await _pump(tester, deskRpc(), panel);
      await app.openSupport();
      await app.openSupport();
      expect(panel.opened, hasLength(1));
      expect(panel.shows, 1);
      await tester.pump(supportStartLimit);
      expect(panel.warned, isNotNull);
    });

    testWidgets('the session ends before that: no words, no page', (
      tester,
    ) async {
      final panel = FakeDeskPanel(starts: false);
      final app = await _pump(tester, deskRpc(), panel);
      await app.openSupport();
      app.container.read(authProvider.notifier).adopt(_otherBase());
      await tester.pumpAndSettle();
      await tester.pump(supportStartLimit);
      expect(panel.alive, isFalse);
      expect(panel.warned, isNull);
    });
  });

  group('the end of the session', () {
    testWidgets('«Вийти» takes the page away; the next login signs anew', (
      tester,
    ) async {
      final panel = FakeDeskPanel();
      final rpc = deskRpc();
      final app = await _pump(tester, rpc, panel);
      await app.openSupport();
      await app.container.read(authProvider.notifier).logout();
      await tester.pumpAndSettle();
      expect(app.location, startsWith('/login'));
      expect(panel.alive, isFalse);
      expect(app.container.read(supportPageProvider), isNull);

      await app.login.logIn(olegId, 'secret1');
      await app.openSupport();
      expect(panel.opened, hasLength(2));
      expect(rpc.count(_identity), 2);
    });

    testWidgets('a session the server ended takes the page away', (
      tester,
    ) async {
      final panel = FakeDeskPanel();
      final rpc = deskRpc();
      final app = await _pump(tester, rpc, panel);
      // A session of the login, so that the client knows its token.
      await app.container.read(authProvider.notifier).logout();
      await tester.pumpAndSettle();
      await app.login.logIn(olegId, 'secret1');
      await app.openSupport();
      expect(panel.alive, isTrue);
      rpc.onError('some.read', auth1007('SESSION_ENDED', 'ENDED_BY_ADMIN'));
      await expectLater(rpc.call('some.read'), throwsA(isA<RpcException>()));
      await tester.pumpAndSettle();
      expect(app.location, startsWith('/login'));
      expect(panel.alive, isFalse);
    });

    testWidgets('another base takes the page away', (tester) async {
      final panel = FakeDeskPanel();
      final app = await _pump(tester, deskRpc(), panel);
      await app.openSupport();
      app.container.read(authProvider.notifier).adopt(_otherBase());
      await tester.pumpAndSettle();
      expect(panel.alive, isFalse);
      expect(panel.destroyed, 1);
    });

    testWidgets('a new name of the same person does not', (tester) async {
      final panel = FakeDeskPanel();
      final app = await _pump(tester, deskRpc(), panel);
      await app.openSupport();
      app.container.read(authProvider.notifier).renamed('Олег Петрук');
      await tester.pumpAndSettle();
      expect(panel.alive, isTrue);
      expect(panel.destroyed, 0);
    });

    testWidgets('a signature that comes after it opens nothing', (
      tester,
    ) async {
      final panel = FakeDeskPanel();
      final late = Completer<JsonMap>();
      final rpc = deskRpc()..on(_identity, (_) => late.future);
      final app = await _pump(tester, rpc, panel);
      await app.openSupport();
      app.container.read(authProvider.notifier).adopt(_otherBase());
      await tester.pumpAndSettle();
      late.complete(olegIdentity);
      await tester.pumpAndSettle();
      expect(panel.opened, isEmpty);
      // The next one is not held up by it.
      rpc.onValue(_identity, olegIdentity);
      await app.openSupport();
      expect(panel.opened, hasLength(1));
    });
  });

  group('a failure', () {
    testWidgets('of the signature: its text and the plain address of the page, '
        'and nothing is open; the next try works', (tester) async {
      final panel = FakeDeskPanel();
      final rpc = deskRpc()
        ..onError(
          _identity,
          const RpcException(
            code: RpcErrorCode.businessRule,
            message: 'Підтримку на цьому сервері вимкнено',
          ),
        );
      final app = await _pump(tester, rpc, panel);
      await app.openSupport();
      expect(
        app.screen,
        showsText(
          'Підтримку на цьому сервері вимкнено. '
          'Сторінка підтримки: $supportPage',
        ),
      );
      expect(panel.opened, isEmpty);

      rpc.onValue(_identity, olegIdentity);
      await app.openSupport();
      expect(panel.opened, hasLength(1));
    });

    testWidgets('an answer without the signature opens nothing', (
      tester,
    ) async {
      final panel = FakeDeskPanel();
      final rpc = deskRpc()..onValue(_identity, {'id': 'virno_1'});
      final app = await _pump(tester, rpc, panel);
      await app.openSupport();
      expect(app.screen, showsTextContaining('Некоректні дані від сервера'));
      expect(panel.opened, isEmpty);
    });
  });

  group('the page in its frame', () {
    test('may not lead the tab of the program elsewhere', () {
      final may = supportSandbox.split(' ');
      expect(may, containsAll(['allow-scripts', 'allow-same-origin']));
      expect(may.where((p) => p.startsWith('allow-top-navigation')), isEmpty);
    });
  });

  group('the native build', () {
    test('has no panel', () {
      final panel = native.platformDeskPanel()
        ..open(
          supportPage,
          DeskPanelLook.of(AppThemeVariant.virno.spec),
          onLeft: () {},
          onMessage: (_) {},
        )
        ..show()
        ..wait()
        ..warn(Uri.parse(supportPage), onRetry: () {})
        ..unwarn()
        ..close()
        ..destroy();
      expect(panel.embeds, isFalse);
      expect(panel.alive, isFalse);
    });

    testWidgets('opens the page in the browser, signed anew each time', (
      tester,
    ) async {
      final panel = FakeDeskPanel(embeds: false);
      final browser = <String>[];
      final rpc = deskRpc();
      final app = await _pump(tester, rpc, panel, browser: browser);
      await app.openSupport();
      await app.openSupport();
      expect(browser, hasLength(2));
      expect(browser.first, startsWith('$supportPage#uid='));
      expect(rpc.count(_identity), 2);
      expect(panel.opened, isEmpty);
    });

    testWidgets('a browser that does not open: the message has no signed '
        'address', (tester) async {
      final app = await _pump(
        tester,
        deskRpc(),
        FakeDeskPanel(embeds: false),
        browserOpens: false,
      );
      await app.openSupport();
      expect(
        app.screen,
        showsText(
          'Не вдалося відкрити підтримку в браузері. '
          'Сторінка підтримки: $supportPage',
        ),
      );
      expect(app.screen, showsTextContaining('uid=', times: 0));
    });
  });

  group('«Повідомити про проблему»', () {
    testWidgets('a server that takes no reports: the support instead of the '
        'public page', (tester) async {
      final panel = FakeDeskPanel();
      final browser = <String>[];
      final app = await _pump(
        tester,
        deskRpc(reports: false),
        panel,
        browser: browser,
      );
      await app.screen.keys.bugReport();
      expect(panel.opened, hasLength(1));
      expect(browser, isEmpty);
      expect(app.screen.count(BugReportDialogHarness.kind), 0);
    });

    testWidgets('a server that does not sign: the public page, with no error '
        'beside it', (tester) async {
      final panel = FakeDeskPanel();
      final browser = <String>[];
      final rpc = deskRpc(reports: false)
        ..onError(
          _identity,
          const RpcException(code: RpcErrorCode.timeout, message: _broken),
        );
      final app = await _pump(tester, rpc, panel, browser: browser);
      await app.screen.keys.bugReport();
      expect(browser, [issues]);
      expect(panel.opened, isEmpty);
      expect(app.screen, showsTextContaining(_broken, times: 0));

      // Once the server works again, so does the support.
      rpc.onValue(_identity, olegIdentity);
      await app.screen.keys.bugReport();
      expect(panel.opened, hasLength(1));
      expect(browser, hasLength(1));
    });

    testWidgets('neither the signature nor the browser: the message names the '
        'public page', (tester) async {
      final rpc = deskRpc(reports: false)
        ..onError(
          _identity,
          const RpcException(code: RpcErrorCode.timeout, message: _broken),
        );
      final app = await _pump(
        tester,
        rpc,
        FakeDeskPanel(),
        browserOpens: false,
      );
      await app.screen.keys.bugReport();
      expect(app.screen, showsTextContaining(issues));
      expect(app.screen, showsTextContaining('uid=', times: 0));
      expect(app.screen, showsTextContaining(_broken, times: 0));
    });

    testWidgets('a server that is silent: the public page after a short wait, '
        'and its late answer opens nothing', (tester) async {
      final panel = FakeDeskPanel();
      final browser = <String>[];
      final late = Completer<JsonMap>();
      final rpc = deskRpc(reports: false)..on(_identity, (_) => late.future);
      final app = await _pump(tester, rpc, panel, browser: browser);
      await app.screen.keys.bugReport();
      await tester.pump(supportIdentityLimit - const Duration(seconds: 1));
      expect(browser, isEmpty);
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      expect(browser, [issues]);
      late.complete(olegIdentity);
      await tester.pumpAndSettle();
      expect(panel.opened, isEmpty);
      expect(browser, hasLength(1));
    });

    testWidgets('the session ends while the server fails to sign: nothing '
        'opens', (tester) async {
      final panel = FakeDeskPanel();
      final browser = <String>[];
      final late = Completer<JsonMap>();
      final rpc = deskRpc(reports: false)..on(_identity, (_) => late.future);
      final app = await _pump(tester, rpc, panel, browser: browser);
      await app.screen.keys.bugReport();
      app.container.read(authProvider.notifier).adopt(_otherBase());
      await tester.pumpAndSettle();
      late.completeError(
        const RpcException(code: RpcErrorCode.timeout, message: _broken),
      );
      await tester.pumpAndSettle(supportIdentityLimit);
      expect(browser, isEmpty);
      expect(panel.opened, isEmpty);
      expect(app.screen, showsTextContaining(_broken, times: 0));
      expect(app.screen, showsTextContaining(issues, times: 0));
    });

    testWidgets('before the login there is nobody to sign for: the public '
        'page', (tester) async {
      final panel = FakeDeskPanel();
      final browser = <String>[];
      final rpc = deskRpc(signedIn: null, reports: false);
      final app = await _pump(tester, rpc, panel, browser: browser);
      expect(app.location, startsWith('/login'));
      await app.screen.keys.bugReport();
      expect(browser, [issues]);
      expect(panel.opened, isEmpty);
      expect(rpc.count(_identity), 0);
    });

    testWidgets(
      'a database that was closed (not paid for): the login page with '
      'the reason, and there the public page',
      (tester) async {
        const closed = 'Доступ до бази призупинено: пакет virno не оплачено';
        final panel = FakeDeskPanel();
        final browser = <String>[];
        final rpc = deskRpc(reports: false);
        final app = await _pump(tester, rpc, panel, browser: browser);
        // A session of the login, so that the client knows its token.
        await app.container.read(authProvider.notifier).logout();
        await tester.pumpAndSettle();
        await app.login.logIn(olegId, 'secret1');
        rpc.onError(
          _identity,
          const RpcException(
            code: RpcErrorCode.auth,
            message: closed,
            data: {'kind': 'SESSION_ENDED'},
          ),
        );
        await app.screen.keys.bugReport();
        await tester.pumpAndSettle();
        expect(app.location, startsWith('/login'));
        expect(app.screen, showsTextContaining(closed));
        expect(panel.opened, isEmpty);
        expect(browser, isEmpty);

        await app.screen.keys.bugReport();
        expect(browser, [issues]);
        expect(panel.opened, isEmpty);
        expect(rpc.count(_identity), 1);
      },
    );

    testWidgets('a server without a support page: the public page, as before', (
      tester,
    ) async {
      final panel = FakeDeskPanel();
      final browser = <String>[];
      final app = await _pump(
        tester,
        deskRpc(page: null, reports: false),
        panel,
        browser: browser,
      );
      await app.screen.keys.bugReport();
      expect(browser, [issues]);
      expect(panel.opened, isEmpty);
    });

    testWidgets('a server that takes reports keeps the dialog with the '
        'screenshot and the diagnostics', (tester) async {
      final panel = FakeDeskPanel();
      final app = await _pump(tester, deskRpc(), panel);
      await app.screen.keys.bugReport();
      expect(app.screen.count(BugReportDialogHarness.kind), 1);
      expect(panel.opened, isEmpty);
    });
  });
}
