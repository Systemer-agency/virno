// «Користувачі» and «Хто працює», «Мережевий доступ» (the client side), and the
// new screens at the window sizes 1280×700 to 2560×1440.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/users/users_page/users_page.dart';
import 'package:oblik/shell/app_shell/app_shell.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_help.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/fixtures_history.dart';
import '../../../support/fixtures_sections.dart';
import '../../../support/test_app.dart';
import '../access_fixtures.dart';
import '../../help/help_page/help_page_harness.dart';
import 'users_page_harness.dart';

FakeRpc _rpc() => withAccess(standardRpc())
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'user.list',
    (p) => [
      userJson(annaId, 'Анна Коваль', position: 'головний бухгалтер'),
      userJson(olegId, 'Олег Петренко', hasPassword: true),
      if (p['includeDisabled'] == true)
        userJson(
          '0192f000-0000-7000-8000-0000000000f3',
          'Ірина Гнатюк',
          disabled: true,
        ),
    ],
  )
  ..onValue('session.list', [
    {
      'id': 's-anna',
      'user': {'id': annaId, 'name': 'Анна Коваль'},
      'since': '2026-10-30T08:00:00Z',
      'lastSeenAt': '2026-10-30T09:00:00Z',
      'peer': 'local',
      'agent': 'Chrome',
      'self': true,
    },
    {
      'id': 's-oleg',
      'user': {'id': olegId, 'name': 'Олег Петренко'},
      'since': '2026-10-30T08:10:00Z',
      'lastSeenAt': '2026-10-30T09:01:00Z',
      'peer': '192.168.1.15',
      'agent': 'Firefox',
      'editing': [
        {
          'object': 'catalog:c-1',
          'label': 'Контрагент: ТОВ «Альфа»',
          'mode': 'view',
        },
      ],
    },
  ])
  ..on('user.create', (p) => userJson('new-id', p['name'].toString()))
  ..on('user.update', (p) => userJson(p['id'].toString(), p['name'].toString()))
  ..on('user.disable', (p) => userJson(p['id'].toString(), 'x', disabled: true))
  ..on('user.setPassword', (p) => {'id': p['id'], 'hasPassword': true})
  ..on('session.end', (_) => {'ok': true})
  ..on(
    'user.agentToken.list',
    (p) => {
      'items': [
        _tokenJson('t1', 'Claude Desktop', access: 'WRITE'),
        _tokenJson(
          't2',
          'Скрипт звітів',
          userId: olegId,
          user: 'Олег Петренко',
        ),
        if (p['includeRevoked'] == true)
          _tokenJson('t0', 'Старий ноутбук', revoked: true),
      ],
    },
  )
  ..on(
    'user.agentToken.revoke',
    (p) => _tokenJson(p['id'].toString(), 'Claude Desktop', revoked: true),
  );

/// A token of [user] (Анна by default): the agent acts on that user's
/// behalf.
JsonMap _tokenJson(
  String id,
  String label, {
  String access = 'READ',
  String userId = annaId,
  String user = 'Анна Коваль',
  bool revoked = false,
}) => {
  'id': id,
  'user': {'id': userId, 'name': user, 'disabled': false},
  'label': label,
  'tokenHint': 'ab12',
  'access': access,
  'createdAt': '2026-11-01T08:00:00Z',
  'createdBy': 'Анна Коваль',
  'lastUsedAt': '2026-11-09T10:00:00Z',
  'revokedAt': revoked ? '2026-11-05T10:00:00Z' : null,
  'revokedBy': revoked ? 'Анна Коваль' : null,
  'active': !revoked,
};

void main() {
  testWidgets('the users with «(ви)», passwords, state and who is online', (
    tester,
  ) async {
    final rpc = withAuth(_rpc(), signedIn: annaId);
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.adminUsers,
      store: {
        'session.period': '2026-03',
        'auth.lastBase': baseId,
        'auth.token.$baseId': '$baseId.secret-$annaId',
      },
    );
    final users = app.harness(UsersViewHarness.kind);
    expect(app.screen, showsText('Анна Коваль (ви)'));
    expect(app.screen, showsText('Олег Петренко', times: null));
    expect(app.screen, showsText('так'));
    expect(app.screen, showsText('активний', times: 2));
    expect(app.screen, showsText('•', times: 2));
    expect(app.screen, hidesText('Ірина Гнатюк'));
    expect(users.table.columnTexts('Ім\'я'), [
      'Анна Коваль (ви)',
      'Олег Петренко',
    ]);
    expect(users.table.columnTexts('Пароль'), ['ні', 'так']);
    expect(users.table.columnTexts('Зараз у мережі'), ['•', '•']);

    await users.showDisabled.toggle();
    expect(rpc.lastParams('user.list'), {'includeDisabled': true});
    expect(app.screen, showsText('вимкнено'));
    expect(users.table.columnTexts('Стан'), contains('вимкнено'));
  });

  testWidgets('«Записати» of the user dialog names its key for the mouse, '
      'not for a finger', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: AppRoutes.adminUsers);
    final users = app.harness(UsersViewHarness.kind);
    await users.createButton.click();
    expect(users.userDialog.saveButton.text, 'Записати (Ctrl+Enter)');
    await users.userDialog.keys.escape();
    await users.createButton.touch();
    expect(users.userDialog.saveButton.text, 'Записати');
  });

  testWidgets('Ins creates a user from «Ім\'я» and «Посада»', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminUsers);
    final users = app.harness(UsersViewHarness.kind);
    await users.keys.insertRow();
    final dialog = users.userDialog;
    expect(dialog, isShown);
    await dialog.nameField.enterText('Олег Петренко');
    // Enter goes to the next field; Ctrl+Enter saves (Enter in the last field
    // goes on to the main button, as in every FormDialog).
    await dialog.nameField.commit();
    expect(dialog.positionField.hasFocus, isTrue);
    await dialog.positionField.enterText('бухгалтер');
    await dialog.enterPassword('Пароль-1');
    await dialog.roles.box('cashier').toggle();
    await dialog.keys.submit();
    expect(rpc.lastParams('user.create'), {
      'name': 'Олег Петренко',
      'position': 'бухгалтер',
      'password': 'Пароль-1',
      'mustChangePassword': true,
      'roles': ['cashier'],
    });
    expect(users.userDialog, isNotShown);
    // The keyboard is back in the list («Після закриття форми»).
    expect(users.table.hasFocus, isTrue);
  });

  testWidgets('a duplicate name shows the server message under «Ім\'я»', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onError(
        'user.create',
        const RpcExceptionFields(
          'name',
          'Користувач з іменем «Анна Коваль» уже є',
        ).error,
      );
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminUsers);
    final users = app.harness(UsersViewHarness.kind);
    await users.createButton.tap();
    final dialog = users.userDialog;
    await dialog.nameField.enterText('анна  коваль');
    await dialog.enterPassword('Пароль-1');
    await dialog.roles.box('cashier').toggle();
    await dialog.saveButton.tap();
    expect(app.screen, showsText('Користувач з іменем «Анна Коваль» уже є'));
    expect(
      dialog.nameField.errorText,
      'Користувач з іменем «Анна Коваль» уже є',
    );
  });

  testWidgets('a new user is a person: no box «Агент», no kind sent', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminUsers);
    final users = app.harness(UsersViewHarness.kind);
    await users.createButton.tap();
    final dialog = users.userDialog;
    expect(dialog.hasId('field:agent'), isFalse);
    expect(
      dialog,
      showsTextContaining('ШІ-агента окремим користувачем не створюють'),
    );
    await dialog.nameField.enterText('Ірина Гнатюк');
    await dialog.enterPassword('Пароль-1');
    await dialog.roles.box('treasurer').toggle();
    await dialog.keys.submit();
    expect(rpc.lastParams('user.create'), {
      'name': 'Ірина Гнатюк',
      'password': 'Пароль-1',
      'mustChangePassword': true,
      'roles': ['treasurer'],
    });
    // Opened by the button, the dialog gives the keyboard to the list, so Ins
    // works again immediately.
    expect(users.table.hasFocus, isTrue);
  });

  testWidgets('«Токени агентів»: whose, access and the last use; Del '
      'revokes after a confirmation, Ins issues one of your own', (
    tester,
  ) async {
    final rpc = withAuth(_rpc(), signedIn: annaId);
    final app = await pumpApp(
      tester,
      rpc,
      location: '${AppRoutes.adminUsers}?tab=tokens',
      store: {
        'session.period': '2026-03',
        'auth.lastBase': baseId,
        'auth.token.$baseId': '$baseId.secret-$annaId',
      },
    );
    final tokens = app.harness(AgentTokensViewHarness.kind);
    // Every token of the database (no rights yet), with yours marked.
    expect(tokens.table.columnTexts('Чий токен'), [
      'Анна Коваль (ви)',
      'Олег Петренко',
    ]);
    expect(tokens.table.columnTexts('Доступ'), [
      'Читання і запис',
      'Лише читання',
    ]);
    expect(tokens.table.columns, isNot(contains('Персональні дані')));
    expect(tokens.table.columnTexts('Токен'), ['…ab12', '…ab12']);
    expect(tokens.table.columnTexts('Стан'), ['діє', 'діє']);

    await tokens.showRevoked.toggle();
    expect(rpc.lastParams('user.agentToken.list'), {'includeRevoked': true});
    expect(tokens.table.columnTexts('Стан'), ['діє', 'діє', 'відкликано']);

    await tokens.table.rowWithText('Claude Desktop').select();
    await tokens.keys.deleteRow();
    expect(app.screen, showsTextContaining('одразу втратить доступ'));
    await tokens.revokeConfirmButton.tap();
    expect(rpc.lastParams('user.agentToken.revoke'), {'id': 't1'});
    expect(
      app.screen,
      showsText('Токен «Claude Desktop» користувача «Анна Коваль» відкликано'),
    );

    await tokens.table.rowWithText('Claude Desktop').select();
    await tokens.keys.insertRow();
    expect(tokens.dialog, isShown);
    expect(tokens.dialog.labelField.hasFocus, isTrue);
    expect(tokens.dialog.onBehalfNote.text, contains('від вашого імені'));
  });

  testWidgets('«Підключити ШІ-агента…» on both tabs, the menu address and '
      'Ctrl+K open the dialog; it issues a token of the current user', (
    tester,
  ) async {
    final rpc = _rpc()
      ..on(
        'user.agentToken.create',
        (p) => {
          ..._tokenJson('t3', 'Claude Desktop'),
          'token': 'local.agt_0123456789abcdef0123456789abcdef_${'ef' * 32}',
        },
      )
      ..onValue('server.agentSetup.get', {
        'rpcUrl': 'http://127.0.0.1:17380/rpc',
        'channels': const <Object?>[],
        'executable': '/opt/oblik/ledgerd',
        'local': true,
      })
      ..onValue('api.prompt', {'apiHash': 'h', 'text': 'POST {{url}}'});
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminUsers);
    final users = app.harness(UsersViewHarness.kind);
    await users.connectButton.tap();
    var dialog = users.connectDialog;
    expect(dialog.title, 'Підключити ШІ-агента');
    await dialog.labelField.enterText('Claude');
    await dialog.keys.submit();
    expect(rpc.count('user.create'), 0);
    expect(rpc.lastParams('user.agentToken.create'), {
      'label': 'Claude',
      'access': 'READ',
    });
    rpc.clearCalls();
    await dialog.doneButton.tap();
    expect(users.connectDialog, isNotShown);

    // «Адміністрування → Підключити ШІ-агента»: the tokens with the dialog
    app.router.go(AppRoutes.agentConnect);
    await tester.pumpAndSettle();
    final tokens = app.harness(AgentTokensViewHarness.kind);
    dialog = tokens.connectDialog;
    expect(dialog.hasId('dialog:agent-connect'), isTrue);
    await dialog.keys.escape();
    expect(tokens.connectDialog, isNotShown);
    expect(app.location, AppRoutes.agentTokens);
    // The same address opens it again.
    app.router.go(AppRoutes.agentConnect);
    await tester.pumpAndSettle();
    expect(tokens.connectDialog, isShown);
    await tokens.connectDialog.keys.escape();

    await tokens.connectButton.tap();
    expect(tokens.connectDialog, isShown);
    await tokens.connectDialog.keys.escape();

    // Ctrl+K finds it by «ШІ» and opens it
    final palette = await app.shell.openPalette();
    await palette.search('ШІ-агента');
    expect(palette.entries.first, contains('Підключити ШІ-агента'));
    await palette.runSelected();
    expect(app.location, AppRoutes.agentConnect);
    expect(tokens.connectDialog, isShown);
  });

  testWidgets('Del disables the selected user after a confirmation', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminUsers);
    final users = app.harness(UsersViewHarness.kind);
    await users.selectUser('Олег Петренко');
    await users.keys.deleteRow();
    expect(app.screen, showsTextContaining('ім\'я лишиться в журналі'));
    expect(
      app.screen.confirmDialog.message,
      contains('ім\'я лишиться в журналі'),
    );
    await users.disableConfirmButton.tap();
    expect(rpc.lastParams('user.disable'), {'id': olegId});
  });

  testWidgets('the buttons show their keys; Enter changes the selected user; '
      'Del enables a disabled one without a question', (tester) async {
    final rpc = _rpc()
      ..on('user.enable', (p) => userJson(p['id'].toString(), 'Ірина Гнатюк'));
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminUsers);
    final users = app.harness(UsersViewHarness.kind);
    expect(users.list.actions.labels, [
      'Створити',
      'Змінити',
      'Задати пароль…',
      'Права користувача…',
      'Підключити ШІ-агента…',
      'Історія змін',
      'Інші дії',
    ]);
    expect(users.createButton.tooltip, contains('(Ins)'));
    final menu = await users.list.more.open();
    expect(menu.labelOf('markDeletion'), 'Вимкнути (Del)');
    await users.keys.escape();
    await users.selectUser('Олег Петренко');
    await users.keys.enter();
    expect(users.userDialog.nameField.text, 'Олег Петренко');
    await users.userDialog.keys.escape();
    expect(users.userDialog, isNotShown);

    await users.showDisabled.toggle();
    await users.selectUser('Ірина Гнатюк');
    expect(users.list.actions.labelOf('markDeletion'), 'Увімкнути');
    expect(users.list.action('markDeletion').tooltip, contains('(Del)'));
    await users.table.focus();
    await users.keys.deleteRow();
    expect(app.screen.maybe(ConfirmDialogHarness.kind), isNull);
    expect(rpc.lastParams('user.enable'), {
      'id': '0192f000-0000-7000-8000-0000000000f3',
    });
    expect(app.screen, showsText('Користувача «Ірина Гнатюк» увімкнено'));
  });

  testWidgets('«Задати пароль…» of another user warns and needs no current '
      'password', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: AppRoutes.adminUsers);
    final users = app.harness(UsersViewHarness.kind);
    await users.selectUser('Олег Петренко');
    await users.passwordButton.tap();
    final dialog = users.passwordDialog;
    expect(dialog, showsTextContaining('Подію буде записано в журнал'));
    expect(dialog.currentField, isNotShown);
    await dialog.setPassword('123');
    expect(app.screen, showsText('Пароль має бути щонайменше 6 символів'));
    expect(rpc.count('user.setPassword'), 0);
    await dialog.setPassword('secret1');
    expect(rpc.lastParams('user.setPassword'), {
      'id': olegId,
      'password': 'secret1',
      'mustChangePassword': true,
    });
  });

  testWidgets('«Хто працює» ends another session after a confirmation', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.users(sessions: true),
    );
    final sessions = app.harness(SessionsViewHarness.kind);
    expect(app.screen, showsText('192.168.1.15'));
    expect(app.screen, showsText('цей комп\'ютер'));
    expect(app.screen, showsText('переглядає Контрагент: ТОВ «Альфа»'));
    // The user's own session cannot be ended here.
    expect((await sessions.endCommand).enabled, isFalse);
    expect(app.screen, showsText('Олег Петренко'));
    await sessions.table.rowWithText('Олег Петренко').select();
    await sessions.keys.deleteRow();
    expect(app.screen, showsTextContaining('Незаписані зміни'));
    await sessions.endConfirmButton.tap();
    expect(rpc.lastParams('session.end'), {'id': 's-oleg'});
  });

  testWidgets('«Хто працює»: the keys in the labels, why the own session '
      'cannot be ended, Ctrl+Shift+F5 refreshes', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.users(sessions: true),
    );
    final sessions = app.harness(SessionsViewHarness.kind);
    expect(sessions.list.actions.labels, ['Оновити', 'Інші дії']);
    expect(
      sessions.list.action('refresh').tooltip,
      contains('(Ctrl+Shift+F5)'),
    );
    final menu = await sessions.list.more.open();
    expect(menu.labelOf('endSession'), 'Завершити сеанс (Del)');
    expect(
      menu.reasonOf('endSession'),
      'Щоб вийти самому, натисніть «Вийти» в меню користувача',
    );
    await sessions.keys.escape();
    final before = rpc.count('session.list');
    await sessions.keys.refresh();
    expect(rpc.count('session.list'), before + 1);
  });

  testWidgets('«Хто працює» follows by itself: a login or a logout of '
      'anybody (the change `session`) and, on the timer of the poller, what '
      'people open', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.users(sessions: true),
    );
    expect(app.harness(SessionsViewHarness.kind), isShown);
    // A change to something else does not reload the sessions.
    var before = rpc.count('session.list');
    app.feed.push({'entity': 'DOCUMENT', 'id': 'd1', 'action': 'POSTED'});
    await tester.pump();
    await app.screen.settle();
    expect(rpc.count('session.list'), before);
    // Олег logged in somewhere: the list is read immediately.
    app.feed.push({'entity': 'SESSION', 'id': 's-new', 'action': 'LOGIN'});
    await tester.pump();
    await app.screen.settle();
    expect(rpc.count('session.list'), before + 1);
    // Every 3 s while the window is in front, every 30 s while it is behind.
    before = rpc.count('session.list');
    await tester.pump(const Duration(seconds: 3));
    await app.screen.settle();
    expect(rpc.count('session.list'), before + 1);
    await app.lifecycle(AppLifecycleState.inactive);
    before = rpc.count('session.list');
    for (var i = 0; i < 9; i++) {
      await tester.pump(const Duration(seconds: 3));
    }
    expect(rpc.count('session.list'), before);
    await tester.pump(const Duration(seconds: 3));
    await app.screen.settle();
    expect(rpc.count('session.list'), before + 1);
    await app.lifecycle(AppLifecycleState.resumed);

    // Not on the other tabs: nobody looks at the sessions there.
    final page = app.harness(UsersPageHarness.kind);
    await page.tabs.select('Токени агентів');
    before = rpc.count('session.list');
    await tester.pump(const Duration(seconds: 9));
    await app.screen.settle();
    expect(rpc.count('session.list'), before);
  });

  testWidgets('the page: «?tab=sessions» opens «Хто працює», the tab bar '
      'switches back to «Користувачі»', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: AppRoutes.users(sessions: true),
    );
    final page = app.harness(UsersPageHarness.kind);
    expect(page.page.title, 'Користувачі');
    expect(page.tabs.labels, [
      'Користувачі',
      'Ролі',
      'Хто працює',
      'Токени агентів',
    ]);
    expect(page.sessions, isShown);
    expect(page.users, isNotShown);

    await page.tabs.select('Користувачі');
    expect(page.users, isShown);
    expect(page.users.table.rowCount, 2);
  });

  testWidgets('a person without «Користувачі й ролі» (no screen «Користувачі» '
      'in the menu) sees no tab «Ролі»; «?tab=roles» opens «Користувачі»', (
    tester,
  ) async {
    // The server menu without the users screen item.
    final menu = [
      for (final s in recordedSections('trade'))
        {
          ...s,
          'groups': [
            for (final g in asJsonList(s['groups']))
              {
                ...asJsonMap(g),
                'items': [
                  for (final i in asJsonList(asJsonMap(g)['items']))
                    if (asJsonMap(i)['code'] != usersScreen.code) i,
                ],
              },
          ],
        },
    ];
    final rpc = _rpc()..on('meta.sections', (p) => menu);
    final app = await pumpApp(
      tester,
      rpc,
      location: '${AppRoutes.adminUsers}?tab=roles',
    );
    final page = app.harness(UsersPageHarness.kind);
    expect(page.tabs.labels, ['Користувачі', 'Хто працює', 'Токени агентів']);
    expect(page.users, isShown);
    expect(page.roles, isNotShown);
    // Nor is there a column for people's roles: nothing requests the roles.
    expect(page.users.table.columns, isNot(contains('Ролі')));
    expect(rpc.count('access.role.list'), 0);
  });

  group('«Мережевий доступ»', () {
    FakeRpc netRpc({bool? local}) => _rpc()
      ..onValue('server.network.get', {
        'enabled': false,
        'active': false,
        'bind': '127.0.0.1',
        'port': 17380,
        'addresses': ['http://192.168.1.10:17380/'],
        'hostnames': <String>[],
        'idleHours': 12,
        'restartRequired': false,
        'usersWithoutPassword': 2,
        'local': ?local,
      })
      ..on('server.network.set', (_) => {'restartRequired': true});

    testWidgets('switching on warns first, saves and asks for a restart', (
      tester,
    ) async {
      final rpc = netRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.networkSettings,
      );
      final network = app.harness(NetworkSettingsViewHarness.kind);
      expect(app.screen, showsText('http://192.168.1.10:17380/'));
      await network.enabled.toggle();
      final warning = network.warning;
      expect(warning, isShown);
      expect(warning, showsTextContaining('не шифрується'));
      expect(warning, showsTextContaining('Зараз без пароля: 2 користувачі'));
      expect(app.screen, showsTextContaining('не шифрується'));
      await app.screen.button(const Key('network-warning-enable')).tap();
      expect(rpc.lastParams('server.network.set'), {
        'enabled': true,
        'hostnames': <String>[],
        'idleHours': 12,
      });
      expect(network.part('network-restart'), isShown);
      expect(network.part('network-shutdown'), isShown);
    });

    testWidgets('«Скасувати» in the warning changes nothing', (tester) async {
      final rpc = netRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.networkSettings,
      );
      final network = app.harness(NetworkSettingsViewHarness.kind);
      await network.enabled.toggle();
      expect(network.warning.cancelButton.label, 'Скасувати');
      await network.warning.cancel();
      expect(network.warning, isNotShown);
      expect(rpc.count('server.network.set'), 0);
    });

    testWidgets('another computer sees it read-only', (tester) async {
      final rpc = netRpc(local: false);
      final app = await pumpApp(
        tester,
        rpc,
        location: AppRoutes.networkSettings,
      );
      final network = app.harness(NetworkSettingsViewHarness.kind);
      expect(network.part('network-readonly'), isShown);
      expect(network.saveButton, isNotShown);
      expect(network.enabled.isEnabled, isFalse);
      await network.enabled.toggle();
      expect(network.warning, isNotShown);
    });
  });

  testWidgets('the new screens fill the window at every size without '
      'overflow', (tester) async {
    // The test font is much wider than the app's, so a short database name
    // keeps the 1280 px top bar within the window, as in the app.
    final rpc = withAuth(_rpc(), signedIn: annaId, baseName: 'Демо')
      ..on('audit.operation.list', (_) => auditPageJson())
      ..on(
        'audit.operation.get',
        (_) => asJsonMap(asJsonList(auditPageJson()['items']).first),
      )
      ..onValue('audit.stats.get', {'ops': 2, 'retentionDays': 1095})
      ..onValue('server.network.get', {
        'enabled': false,
        'usersWithoutPassword': 0,
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.adminUsers,
      store: {
        'session.period': '2026-03',
        'auth.lastBase': baseId,
        'auth.token.$baseId': '$baseId.secret-$annaId',
      },
      pinnedMenu: true,
    );
    for (final location in [
      AppRoutes.adminUsers,
      AppRoutes.users(sessions: true),
      '${AppRoutes.adminUsers}?tab=tokens',
      '${AppRoutes.adminUsers}?tab=roles',
      // The role form belongs to Enterprise (its package checks the sizes).
      AppRoutes.adminAudit,
      AppRoutes.networkSettings,
    ]) {
      app.router.go(location);
      await tester.pumpAndSettle();
      for (final size in const [
        Size(1000, 700),
        Size(1280, 700),
        Size(1440, 900),
        Size(1920, 1080),
        Size(2560, 1440),
      ]) {
        tester.view.physicalSize = size;
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull, reason: '$location $size');
        // The side panel shows who works here; a window without the panel has
        // the user items in the menu `⋮`.
        expect(
          app.screen.byKey(WidgetHarness.kind, const Key('user-chip')),
          size.width >= SideNavigation.wideFrom ? isShown : isNotShown,
          reason: '$location $size',
        );
      }
    }
    tester.view.physicalSize = const Size(1000, 700);
    await tester.pumpAndSettle();
    final menu = await app.shell.openAppMenu();
    expect(menu.item(const Key('user-menu-header')), isShown);
    expect(app.screen, showsText('Користувач: Анна Коваль'));
    expect(
      menu.item(const Key('user-menu-header')).label,
      'Користувач: Анна Коваль',
    );
    expect(menu.item(const Key('user-chip-logout')), isShown);
  });

  // The screen does not itself overflow on a phone (upright or landscape) or a
  // tablet.
  for (final window in [
    WindowSize.phone,
    WindowSize.phoneLandscape,
    WindowSize.tablet,
  ]) {
    for (final location in [
      AppRoutes.adminUsers,
      '${AppRoutes.adminUsers}?tab=roles',
      '${AppRoutes.adminUsers}?tab=sessions',
      AppRoutes.agentTokens,
    ]) {
      testWidgets('$location on ${window.width.toInt()}×'
          '${window.height.toInt()}', (tester) async {
        final app = await pumpApp(
          tester,
          _rpc(),
          location: location,
          window: window,
        );
        expect(app.location, location);
      });
    }
  }

  testWidgets(
    'F1 on «Ролі» opens «Ролі й права» of the help; on «Користувачі» — the page of the users',
    (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '${AppRoutes.adminUsers}?tab=roles',
        help: FakeHelpSource({
          'users':
              '---\nid: users\ntitle: Користувачі і журнал змін\n'
              'section: admin\norder: 195\n---\n'
              '## Призначення\n\nКористувачі.\n\n'
              '## Ролі й права\n\nРолі.\n',
        }),
      );
      final page = app.harness(UsersPageHarness.kind);
      expect(page.roles, isShown);
      await app.screen.keys.help();
      var at = Uri.parse(app.location);
      expect(at.path, '${AppRoutes.helpRoot}/users');
      expect(at.queryParameters['anchor'], 'ролі-й-права');
      await app.harness(HelpPageHarness.kind).escape();
      expect(Uri.parse(app.location).queryParameters['tab'], 'roles');

      await page.tabs.select('Користувачі');
      await app.screen.keys.help();
      at = Uri.parse(app.location);
      expect(at.path, '${AppRoutes.helpRoot}/users');
      expect(at.queryParameters['anchor'], isNull);
    },
  );
}

/// A 1001 with one field message.
class RpcExceptionFields {
  const RpcExceptionFields(this.field, this.message);

  final String field;
  final String message;

  RpcException get error => RpcException(
    code: RpcErrorCode.validation,
    message: 'Помилка перевірки даних',
    data: {
      'kind': 'VALIDATION',
      'messages': [
        {'field': field, 'message': message},
      ],
    },
  );
}
