// Tests the login screen of a network server (the stand) and of this computer:
// whoever signs in is named however «Хто ви?» is scrolled, and on a network
// server the screen also says where the password comes from. «Повідомити про
// проблему» is offered only where the server takes the report before the login
// (`auth.status.get` `bugReportWithoutLogin`); elsewhere the card and
// Ctrl+Shift+B say it is sent after the login. The card links the source of the
// program before the login.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/community_links.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/url_opener.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/features/auth/login_fields.dart';
import 'package:oblik/features/bug_report/bug_report_scope.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import '../../bug_report/bug_report_dialog/bug_report_dialog_harness.dart';

const _sent = {
  'number': 7,
  'url': 'https://example.org/issues/7',
  'queued': false,
  'id': '20261207-101500-abcdef',
};

/// No screenshot, so the dialog opens immediately (the real one needs the
/// engine).
final _noShot = screenshotTakerProvider.overrideWithValue(() async => null);

void main() {
  testWidgets('a network server: who signs in, where the password comes '
      'from, no report before the login — after it, the report', (
    tester,
  ) async {
    final rpc = withAuth(standardRpc(), network: true)
      ..onValue('bug.report', _sent);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      overrides: [_noShot],
    );
    expect(app.location, startsWith('/login'));
    final login = app.login;

    // The user the client chose is named above the password.
    expect(
      login.loginAs,
      showsText('Вхід як: Анна Коваль — головний бухгалтер'),
    );
    // Анна has no password: the administrator of the database sets it (a
    // notice, no fields, and so no hint under a password).
    expect(login.adminSetsPasswordNotice, isShown);
    expect(login.passwordHint, isNotShown);

    await login.user(olegId).tap();
    expect(login.loginAs, showsText('Вхід як: Олег Петренко'));
    expect(login.passwordHint, showsText(passwordFromAdminHint));

    // There is no button that would always get 1007; the line replaces it.
    expect(login.bugReportButton, isNotShown);
    expect(login.reportAfterLogin, showsText(reportAfterLoginText));
    // Ctrl+Shift+B says the same and opens nothing.
    await app.screen.keys.bugReport();
    expect(app.screen.count(BugReportDialogHarness.kind), 0);
    expect(app.screen, showsText(reportAfterLoginText, times: 2));
    expect(rpc.count('bug.report'), 0);
    expect(rpc.count('bug.token.get'), 0);

    // After the login the same user reports a problem.
    await login.logIn(olegId, 'secret1');
    expect(app.location, '/catalogs');
    await app.screen.keys.bugReport();
    expect(app.screen.count(BugReportDialogHarness.kind), 1);
    await app.screen.bugReportDialog.titleField.enterText('Не входить');
    await app.screen.keys.submit();
    expect(rpc.count('bug.report'), 1);
  });

  testWidgets('a build without reports of its own: the login screen offers '
      'the button, it opens the public page of issues', (tester) async {
    // The open build names no repository for reports (`system.info.get`
    // `bugReports: false`): a network server takes no report before the login,
    // yet the page of issues needs no login.
    const issues = 'https://github.com/example-org/oblik-ce/issues';
    final opened = <String>[];
    final rpc = withAuth(standardRpc(), network: true);
    final info = rpc.handlerOf('system.info.get')!;
    rpc.on(
      'system.info.get',
      (p) async => {
        ...asJsonMap(await info(p)),
        'bugReports': false,
        'issuesUrl': issues,
      },
    );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      overrides: [
        _noShot,
        urlOpenerProvider.overrideWithValue((url) async {
          opened.add(url);
          return true;
        }),
      ],
    );
    expect(app.location, startsWith('/login'));
    final login = app.login;
    expect(login.reportAfterLogin, isNotShown);
    await login.bugReportButton.tap();
    expect(opened, [issues]);
    await app.screen.keys.bugReport();
    expect(opened, [issues, issues]);
    expect(app.screen.count(BugReportDialogHarness.kind), 0);
    expect(rpc.count('bug.report'), 0);
    expect(rpc.count('bug.token.get'), 0);
  });

  testWidgets('the source and the licence are offered before the login', (
    tester,
  ) async {
    final opener = FakeUrlOpener();
    final app = await pumpApp(
      tester,
      withAuth(standardRpc(), network: true),
      location: '/catalogs',
      overrides: [_noShot, opener.override],
    );
    expect(app.login, showsTextContaining('AGPL-3.0'));
    await app.login.source.tap();
    expect(opener.opened, [sourceCodeUrl]);
  });

  testWidgets('this computer: the report before the login, no hint about '
      'the administrator', (tester) async {
    final rpc = withAuth(standardRpc())..onValue('bug.report', _sent);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      overrides: [_noShot],
    );
    final login = app.login;
    await login.user(olegId).tap();
    expect(login.loginAs, showsText('Вхід як: Олег Петренко'));
    expect(login.passwordHint, isNotShown);
    expect(login.bugReportButton, isShown);
    expect(login.reportAfterLogin, isNotShown);
    await app.screen.keys.bugReport();
    expect(app.screen.count(BugReportDialogHarness.kind), 1);
  });

  testWidgets('the person remembered at the end of a long list is scrolled '
      'into view and named', (tester) async {
    final people = [
      for (var i = 0; i < 14; i++)
        userJson(
          '01900000-0000-7000-8000-0000000000${i.toString().padLeft(2, '0')}',
          'Колега $i',
          hasPassword: true,
        ),
    ];
    final last = people.last['id']! as String;
    final rpc = withAuth(standardRpc(), network: true)
      ..on(
        'auth.user.list',
        (_) => <String, Object?>{
          'base': {'id': baseId, 'name': 'ТОВ «Приклад Трейд»'},
          'needsFirstUser': false,
          'canSetFirstPassword': false,
          'users': people,
        },
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastUser(testServer, baseId): last,
      },
    );
    final login = app.login;
    expect(login.offeredUser, last);
    expect(login.loginAs, showsText('Вхід як: Колега 13'));
    // The row of the chosen user lies within the list (which scrolls past 320
    // px), not hidden below its edge: it is above «Вхід як», which is under the
    // list.
    final row = login.user(last).rect;
    expect(row.bottom, lessThanOrEqualTo(login.loginAs.rect.top));
    expect(row.top, greaterThanOrEqualTo(login.users.rect.top));
  });
}
