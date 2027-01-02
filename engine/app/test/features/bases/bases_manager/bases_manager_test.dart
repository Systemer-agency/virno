// Tests «Керування базами» on the login screen: the list of the server's
// databases, «Увійти» into one of them, «Створити базу…», the reset and the
// deletion of any database with the server administrator password, the
// «Адміністратор програми» card, the state of the databases after a program
// update. The program itself has no «Бази»: the open database is renamed,
// copied and backed up in «Адміністрування → Ця база» (`base_page_test.dart`).
import 'dart:async';

import 'package:flutter/foundation.dart';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui/ds/ds.dart' show DsNotice, StatusTone;
import 'package:oblik/core/ui/typed_ahead.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/features/bases/bases_api.dart';
import 'package:oblik/features/bases/bases_manager/bases_manager.dart'
    show basesUpgradePollPause, describeBase;

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import '../../auth/server_admin_password_dialog/server_admin_password_dialog_harness.dart';
import '../../auth/server_password_dialog/server_password_dialog_harness.dart';
import '../server_journal_dialog/server_journal_dialog_harness.dart';
import 'bases_manager_harness.dart';

const demoBase = 'demo-tov-pryklad-treid-torhivlia-1a2b';
const ownBase = 'moia-testova-tov-3c4d';

/// The database list on the login screen.
const basesLocation = '/login?bases=1';

/// `infobase.list` without a current database: the server keeps none, and the
/// client remembers its own ([remembering]).
JsonMap registry() => {
  'dataDir': '~/.local/share/virno',
  'bases': [
    {
      'id': demoBase,
      'name': 'Демо: ТОВ «Приклад Трейд» (торгівля)',
      'template': 'demo_trade',
      'templateYear': 2025,
      'lastOpenedAt': '2026-03-20T09:00:00Z',
      'sizeBytes': 13002342,
    },
    {
      'id': ownBase,
      'name': 'Моя тестова ТОВ',
      'template': 'empty',
      'lastOpenedAt': '2026-03-17T09:00:00Z',
    },
  ],
};

/// The store of a client that last opened [base] on the test server (what the
/// client remembers is keyed by the server address).
Map<String, String> remembering([
  String? base = demoBase,
  String period = '2026-03',
]) => {'session.period': period, AuthStoreKeys.lastBase(testServer): ?base};

/// A fake server without users (`--auth optional` in the tests, so the shell
/// opens without a login) with the registry [reg] and the database methods.
FakeRpc basesRpc([JsonMap? reg]) {
  final rpc = standardRpc()
    ..onValue('infobase.list', reg ?? registry())
    ..onValue('infobase.create', {'id': 'nova-baza-5e6f'})
    ..onValue('infobase.rename', {})
    ..onValue('infobase.delete', {'trashPath': 'trash/moia'})
    ..onValue('infobase.backup.list', [
      {
        'file': '2026-03-19_10-00-00_daily.db',
        'createdAt': '2026-03-19T10:00:00Z',
      },
    ])
    ..onValue('infobase.backup.create', {'backup': '2026-03-20_manual.db'})
    ..onValue('infobase.restore', {});
  return rpc;
}

/// [basesRpc] whose `infobase.list` includes the database of `infobase.create`
/// once it is made, as the server's registry does: the client reloads the
/// registry after a new database, and an empty one would bring «Перший запуск»
/// back. [created] is the response of `infobase.create` (its `seeding` goes
/// into the registry too).
FakeRpc growingRpc([JsonMap? reg, JsonMap? created]) {
  final before = reg ?? registry();
  final answer = created ?? {'id': 'nova-baza-5e6f'};
  JsonMap? made;
  return basesRpc(before)
    ..on('infobase.create', (p) {
      made = {
        'id': answer['id'],
        'name': p['name'],
        'template': p['template'],
        'seeding': ?answer['seeding'],
      };
      return answer;
    })
    ..on(
      'infobase.list',
      (_) => {
        ...before,
        'bases': [...(before['bases']! as List), ?made],
      },
    );
}

/// A fake server with users and with the server administrator password
/// «admin123» set; nobody is signed in. [reset] is the response of
/// `infobase.reset` (by the password, like `infobase.delete`).
FakeRpc serverRpc({
  JsonMap serverAdmin = serverAdminSet,
  Object? reset = const {'backup': 'backups/x_before-reset.db'},
}) => withServerAdmin(
  withAuth(basesRpc(), serverAdmin: serverAdmin)
    ..onValue('infobase.list', registry()),
  also: {
    'infobase.delete': {'trashPath': 'trash/moia'},
    'infobase.reset': reset,
  },
);

void main() {
  BasesManagerHarness bases(TestApp app) =>
      app.harness(BasesManagerHarness.kind);

  testWidgets('«Керування базами…» of the login form asks for the password of '
      'the administrator and opens the list; Esc and «Назад до входу» go '
      'back to the form', (tester) async {
    final rpc = serverRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs',
      store: remembering(),
    );
    expect(app.location, startsWith('/login'));
    final login = app.login;
    expect(login.basesButton, showsText('Керування базами…'));
    // The keyboard was on a button of the frame, which stays (Tab had passed
    // «Повідомити про проблему»).
    await login.bugReportButton.focus();
    final list = bases(app);
    // Without the password, the form stays.
    await login.openBases();
    final password = ServerPasswordDialogHarness.on(app.screen);
    await password.keys.escape();
    expect(list, isNotShown);
    expect(login.submitButton, isShown);
    await login.openBases();
    await password.enter('admin123');
    expect(list.row(demoBase), isShown);
    expect(list.row(ownBase), isShown);
    expect(login.submitButton, isNotShown);
    // The keyboard is in the list immediately (not on the frame's bug report
    // button), so Ins opens the steps of a new database.
    await list.keys.insertRow();
    expect(app.screen.first(FirstRunWizardHarness.kind), isShown);
    await app.screen.first(FirstRunWizardHarness.kind).keys.escape();
    expect(list.row(demoBase), isShown);
    await list.keys.escape();
    expect(list, isNotShown);
    expect(login.submitButton, isShown);
    await login.openBases();
    await password.enter('admin123');
    await list.backButton.tap();
    expect(login.submitButton, isShown);
    // From the keyboard: Enter on «Керування базами…» reached by Tab is that
    // button, not «Увійти (Enter)» of the form.
    await login.basesButton.focus();
    await login.keys.enter();
    await password.enter('admin123');
    expect(list.row(demoBase), isShown);
    expect(login.submitButton, isNotShown);
    expect(rpc.count('auth.login'), 0);
    // No server action ran.
    expect(rpc.count('infobase.reset'), 0);
    expect(rpc.count('infobase.delete'), 0);
  });

  testWidgets('the list marks the base of the login form; ↑↓ and Enter choose '
      'another one: the form of its login', (tester) async {
    final rpc = serverRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(ownBase),
    );
    final list = bases(app);
    expect(list, showsText('Демо: ТОВ «Приклад Трейд» (торгівля)'));
    expect(list, showsTextContaining('~/.local/share/virno'));
    expect(list.currentMark(ownBase), isShown);
    expect(list.currentMark(demoBase), isNotShown);
    await list.keys.send(LogicalKeyboardKey.arrowUp);
    await list.keys.enter();
    expect(list, isNotShown);
    final login = app.login;
    expect(login.baseList.value, 'Демо: ТОВ «Приклад Трейд» (торгівля)');
    // Nothing is opened before the login: the database comes with the token.
    expect(rpc.count('auth.login'), 0);
    expect(app.location, startsWith('/login'));
  });

  testWidgets('a finger opens a base with a tap and selects it with a long '
      'press; the mouse selects with a click (mobile iteration 1 §0)', (
    tester,
  ) async {
    final rpc = serverRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(demoBase),
    );
    final list = bases(app);
    // A click selects and chooses nothing.
    await list.select(ownBase);
    expect(list, isShown);
    // A long press with a finger selects, and «Скинути…» names that database.
    await list.holdRow(ownBase);
    expect(list, isShown);
    await (await list.moreCommands.touchOpen()).touchEntry('reset');
    final reset = app.screen.first(ResetBaseDialogHarness.kind);
    expect(reset, showsText('Скинути базу «Моя тестова ТОВ»?'));
    await reset.dismiss();
    // A finger tap chooses the database, like «Увійти».
    await list.touchRow(ownBase);
    expect(list, isNotShown);
    expect(app.login.baseList.value, 'Моя тестова ТОВ');
  });

  for (final (window, phone) in [
    (WindowSize.phone, true),
    (WindowSize.tablet, false),
  ]) {
    testWidgets('a row on ${window.width.toInt()} px: the description '
        '${phone ? 'under' : 'beside'} the name', (tester) async {
      final app = await pumpApp(
        tester,
        serverRpc(),
        location: basesLocation,
        window: window,
        store: remembering(),
      );
      final list = bases(app);
      final name = list.nameOf(demoBase).rect;
      final description = list.descriptionOf(demoBase).rect;
      expect(description.top >= name.bottom, phone);
      // The name keeps the width of a line, not a letter.
      expect(name.width, greaterThan(150));
    });
  }

  // In a phone window «Увійти» stays a button and the rest move into «⋮» beside
  // it, where a finger runs them. A wider window shows every button.
  for (final window in [WindowSize.phone, WindowSize.phoneLandscape]) {
    testWidgets('${window.width.toInt()}×${window.height.toInt()}: «Увійти» '
        'and «⋮» in one line, a finger resets from «⋮»', (tester) async {
      final app = await pumpApp(
        tester,
        serverRpc(),
        location: basesLocation,
        window: window,
        store: remembering(demoBase),
      );
      final list = bases(app);
      final line = list.actionLine;
      expect(line.actionIds, ['choose']);
      expect(line.menus, 1);
      final choose = list.chooseButton.rect;
      final more = list.moreCommands.rect;
      expect(
        (more.center.dy - choose.center.dy).abs(),
        lessThan(choose.height),
      );
      final menu = await list.moreCommands.touchOpen();
      expect(menu.ids, ['create', 'reset', 'markDeletion']);
      // A finger: the labels without the keys.
      expect(menu.labelOf('markDeletion'), 'Видалити…');
      await menu.touchEntry('reset');
      expect(
        app.screen.first(ResetBaseDialogHarness.kind),
        showsText('Скинути базу «Демо: ТОВ «Приклад Трейд» (торгівля)»?'),
      );
    });
  }

  for (final window in [WindowSize.tablet, const Size(1280, 700)]) {
    testWidgets('${window.width.toInt()}×${window.height.toInt()}: the '
        'commands under the list are buttons, the red ones are in «⋮»', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        serverRpc(),
        location: basesLocation,
        window: window,
        store: remembering(demoBase),
      );
      final list = bases(app);
      final line = list.actionLine;
      expect(line.actionIds, ['choose', 'create']);
      expect(line.menus, 1);
      final menu = await list.moreCommands.open();
      expect(menu.ids, ['reset', 'markDeletion']);
    });
  }

  // A long description beside a long name must not squeeze the name to a few
  // letters a line on a tablet.
  for (final window in [
    WindowSize.tablet,
    WindowSize.phoneLandscape,
    const Size(1280, 700),
  ]) {
    testWidgets('a long name and a long description on '
        '${window.width.toInt()}×${window.height.toInt()}: the name keeps a '
        'line', (tester) async {
      final reg = registry();
      final list = [...reg['bases']! as List];
      list[0] = {
        ...list[0] as Map,
        'name':
            'Демо: ТОВ «Приклад Трейд» (торгівля), копія для перевірки '
            'закриття року',
        'upgrade': {
          'state': 'DONE',
          'left': ['2026-01', '2026-02'],
        },
      };
      final app = await pumpApp(
        tester,
        serverRpc()..onValue('infobase.list', {...reg, 'bases': list}),
        location: basesLocation,
        window: window,
        store: remembering(),
      );
      final page = bases(app);
      expect(page.descriptionOf(demoBase).text, contains('місяці лишено'));
      final row = page.row(demoBase).rect;
      final name = page.nameOf(demoBase).rect;
      final description = page.descriptionOf(demoBase).rect;
      expect(name.width, greaterThanOrEqualTo(DsNotice.minTextWidth));
      expect(description.right, lessThanOrEqualTo(row.right));
      expect(description.overlaps(name), isFalse);
    });
  }

  testWidgets('the last base is remembered per server address: the same id '
      'remembered for another server does not choose it here', (tester) async {
    final app = await pumpApp(
      tester,
      serverRpc(),
      location: basesLocation,
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase('http://192.168.1.10:17380'): ownBase,
      },
    );
    final list = bases(app);
    // The server's last database (`auth.status.get`) is not in the registry, so
    // the first one is the database of the form.
    expect(list.currentMark(ownBase), isNotShown);
    expect(list.currentMark(demoBase), isShown);
  });

  testWidgets('an older client\'s unkeyed last base is still marked and moves '
      'under the server address', (tester) async {
    final app = await pumpApp(
      tester,
      serverRpc(),
      location: basesLocation,
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.legacyLastBase: ownBase,
      },
    );
    expect(bases(app).currentMark(ownBase), isShown);
    expect(app.store.getString(AuthStoreKeys.lastBase(testServer)), ownBase);
    expect(app.store.getString(AuthStoreKeys.legacyLastBase), isNull);
  });

  testWidgets('«Скинути…» of any base: its name typed, then the password of '
      'the administrator of the server; the backup is told', (tester) async {
    final rpc = serverRpc(
      reset: {
        'backup':
            'backups/moia-testova-tov-3c4d/2026-03-20_10-00-00_before-reset.db',
      },
    );
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final list = bases(app);
    expect(list, showsTextContaining('створить її резервну копію'));
    await list.select(ownBase);
    final reset = await list.reset();
    expect(reset, showsText('Скинути базу «Моя тестова ТОВ»?'));
    expect(reset.confirmButton.isEnabled, isFalse);
    await reset.typeName('Моя');
    expect(reset.confirmButton.isEnabled, isFalse);
    await reset.typeName(' моя тестова тов ');
    await reset.confirmButton.tap();
    final password = ServerPasswordDialogHarness.on(app.screen);
    expect(password.title, 'Скинути базу');
    await password.enter('admin123');
    expect(rpc.lastParams('infobase.reset'), {
      'id': ownBase,
      'confirm': ' моя тестова тов ',
      'mode': 'empty',
      'serverPassword': 'admin123',
    });
    expect(app.screen, showsTextContaining('скинуто: вона порожня'));
    expect(app.screen, showsTextContaining('before-reset.db'));
    // The list stays, and nobody is signed in.
    expect(list, isShown);
    expect(app.location, startsWith('/login'));
  });

  testWidgets('«Скинути…» to a demo company offers no «Повний» here; the '
      'dialog cancelled keeps the base, the password cancelled too', (
    tester,
  ) async {
    final rpc = serverRpc()..onValue('infobase.template.list', volumeTemplates);
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final list = bases(app);
    var reset = await list.reset();
    expect(
      reset,
      showsText('Скинути базу «Демо: ТОВ «Приклад Трейд» (торгівля)»?'),
    );
    // Nobody is signed in, and the months of a full database need a session
    // (`infobase.demo.extend`); «Ця база» offers it.
    await reset.chooseTemplateMode();
    expect(reset.templates.year, isShown);
    expect(reset.templates.volume, isNotShown);
    await reset.dismiss();
    reset = await list.reset();
    await reset.typeName('Демо: ТОВ «Приклад Трейд» (торгівля)');
    await reset.confirmButton.tap();
    await ServerPasswordDialogHarness.on(app.screen).keys.escape();
    expect(rpc.count('infobase.reset'), 0);
  });

  testWidgets('«Видалити…» (Del): the name, then the password of the '
      'administrator of the server; the list goes on without the base', (
    tester,
  ) async {
    final rpc = serverRpc();
    var deleted = false;
    rpc.on('infobase.list', (_) {
      final r = registry();
      return {
        ...r,
        'bases': [
          for (final b in r['bases']! as List)
            if (!deleted || (b as Map)['id'] != ownBase) b,
        ],
      };
    });
    final delete = rpc.handlerOf('infobase.delete')!;
    rpc.on('infobase.delete', (p) async {
      final r = await delete(p);
      deleted = true;
      return r;
    });
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(ownBase),
    );
    final list = bases(app);
    await list.keys.deleteRow();
    final confirm = app.screen.confirmByNameDialog;
    expect(confirm, showsText('Видалити базу «Моя тестова ТОВ»?'));
    expect(confirm, showsTextContaining('перенесено до кошика'));
    expect(confirm.actionButton.isEnabled, isFalse);
    await confirm.typeName('моя тестова тов');
    await confirm.run();
    final password = ServerPasswordDialogHarness.on(app.screen);
    expect(password.title, 'Видалити базу');
    await password.enter('wrong1');
    expect(
      password.passwordField.errorText,
      'Неправильний пароль адміністратора програми',
    );
    expect(rpc.count('infobase.delete'), 0);
    await password.enter('admin123');
    expect(rpc.lastParams('infobase.delete'), {
      'id': ownBase,
      'confirm': 'моя тестова тов',
      'serverPassword': 'admin123',
    });
    expect(app.screen, showsTextContaining('Базу «Моя тестова ТОВ» видалено'));
    expect(list.row(ownBase), isNotShown);
    expect(list.row(demoBase), isShown);
    // Back in the form, the database of the form is one that exists.
    await list.keys.escape();
    expect(
      app.login.baseField,
      showsText('Демо: ТОВ «Приклад Трейд» (торгівля)'),
    );
  });

  testWidgets('a 1006 of another kind is a plain error', (tester) async {
    final rpc = serverRpc()
      ..onError(
        'infobase.reset',
        const RpcException(
          code: RpcErrorCode.businessRule,
          message: 'У базі зараз працюють: текст без data.kind',
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final list = bases(app);
    await list.select(ownBase);
    final reset = await list.reset();
    await reset.typeName('Моя тестова ТОВ');
    await reset.confirmButton.tap();
    await ServerPasswordDialogHarness.on(app.screen).enter('admin123');
    expect(app.screen.otherSessionsDialog, isNotShown);
    expect(rpc.count('infobase.reset'), 1);
    expect(app.screen, showsTextContaining('текст без data.kind'));
  });

  // Resetting a database where other people work names them and resets only
  // after «Завершити їхні сеанси» (`force`).
  testWidgets('reset with other sessions asks to end them, then forces', (
    tester,
  ) async {
    final rpc = serverRpc(reset: null);
    final password = rpc.handlerOf('infobase.reset')!;
    rpc.on('infobase.reset', (p) async {
      await password(p);
      if (p['force'] != true) {
        throw const RpcException(
          code: RpcErrorCode.businessRule,
          message:
              'У базі зараз працюють: Олег Петренко (з 10:12, '
              '192.168.1.15). Попросіть їх вийти або повторіть із '
              '«Завершити їхні сеанси»',
          data: {
            'kind': 'OTHER_SESSIONS',
            'sessions': [
              {
                'id': 's-oleg',
                'user': {'id': 'u-oleg', 'name': 'Олег Петренко'},
                'since': '2026-11-05T08:12:00.000Z',
                'peer': '192.168.1.15',
              },
            ],
          },
        );
      }
      return {'backup': 'backups/x_before-reset.db'};
    });
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final list = bases(app);
    await list.select(ownBase);
    final reset = await list.reset();
    await reset.typeName('Моя тестова ТОВ');
    await reset.confirmButton.tap();
    // The list shows its progress bar while the question is open.
    HarnessSettle.framesOnly();
    await ServerPasswordDialogHarness.on(app.screen).enter('admin123');
    expect(app.screen.otherSessionsDialog, isShown);
    expect(app.screen, showsTextContaining('Олег Петренко'));
    await app.screen.endOtherSessionsButton.tap();
    await tester.pumpAndSettle();
    expect(rpc.paramsOf('infobase.reset').map((p) => p['force']), [null, true]);
    // The password is kept, so the forced call does not ask for it again.
    expect(rpc.paramsOf('infobase.reset').map((p) => p['serverPassword']), [
      'admin123',
      'admin123',
    ]);
    expect(app.screen, showsTextContaining('before-reset.db'));
  });

  testWidgets('«Увійти як адміністратор програми»: the password is checked '
      'once and kept; the journal opens without asking; «Вийти» forgets '
      'it', (tester) async {
    final rpc = serverRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final list = bases(app);
    expect(
      list.serverAdminBar,
      showsTextContaining('Для входу в базу він не потрібен'),
    );
    expect(list.serverAdminLeaveButton, isNotShown);

    await list.serverAdminEnterButton.tap();
    final dialog = ServerPasswordDialogHarness.on(app.screen);
    expect(dialog, showsText('Вхід адміністратора програми'));
    await dialog.enter('wrong1');
    expect(
      dialog.passwordField.errorText,
      'Неправильний пароль адміністратора програми',
    );
    await dialog.enter('admin123');
    expect(dialog, isNotShown);
    expect(
      list.serverAdminBar,
      showsTextContaining('Ви ввійшли як адміністратор програми'),
    );

    // Neither the journal nor the deletion asks for the password again.
    final asked = rpc.count('server.journal.list');
    await list.serverJournalButton.tap();
    final journal = ServerJournalDialogHarness.on(app.screen);
    expect(journal.title, 'Журнал серверних дій');
    expect(rpc.count('server.journal.list'), asked + 1);
    expect(rpc.lastParams('server.journal.list')['serverPassword'], 'admin123');
    await journal.keys.escape();
    await list.select(ownBase);
    await list.delete();
    final confirm = app.screen.confirmByNameDialog;
    await confirm.typeName('Моя тестова ТОВ');
    await confirm.run();
    expect(ServerPasswordDialogHarness.on(app.screen), isNotShown);
    expect(rpc.lastParams('infobase.delete')['serverPassword'], 'admin123');

    await list.serverAdminLeaveButton.tap();
    expect(list.serverAdminEnterButton, isShown);
    await list.serverJournalButton.tap();
    expect(ServerPasswordDialogHarness.on(app.screen), isShown);
  });

  // The list is on the login screen, before anybody signs in; a password left
  // in memory after «Назад до входу» would let whoever comes to the screen next
  // delete a database without it.
  testWidgets('back to the login form forgets the password of the '
      'administrator of the server', (tester) async {
    final rpc = serverRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final list = bases(app);
    await list.serverAdminEnterButton.tap();
    await ServerPasswordDialogHarness.on(app.screen).enter('admin123');
    expect(
      list.serverAdminBar,
      showsTextContaining('Ви ввійшли як адміністратор програми'),
    );

    await list.keys.escape();
    expect(list, isNotShown);
    // «Керування базами…» asks for the password again. The message of the
    // sign-in lies over the button until it goes away.
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
    await app.login.openBases();
    expect(ServerPasswordDialogHarness.on(app.screen), isShown);
    expect(list, isNotShown);
    expect(rpc.count('infobase.delete'), 0);
  });

  // The administrator password can be changed where the databases are managed,
  // not only in the settings of an open database.
  testWidgets('«Змінити пароль…» of the administrator of the program: the '
      'new one is kept while the bases are open', (tester) async {
    final rpc = serverRpc()..onValue('server.adminPassword.set', {});
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final list = bases(app);
    expect(list.serverAdminPasswordButton, showsText('Змінити пароль…'));
    await list.serverAdminPasswordButton.tap();
    final dialog = ServerAdminPasswordDialogHarness.on(app.screen);
    await dialog.change('admin123', 'новий-пароль');
    expect(rpc.lastParams('server.adminPassword.set'), {
      'password': 'новий-пароль',
      'serverPassword': 'admin123',
    });
    expect(
      app.screen.snackMessages.join(),
      contains('Пароль адміністратора програми збережено'),
    );
    expect(list.serverAdminLeaveButton, isShown);
  });

  testWidgets('a password of the environment of the server is not changed '
      'here: the reason is said', (tester) async {
    final app = await pumpApp(
      tester,
      serverRpc(
        serverAdmin: const {'passwordSet': true, 'source': 'ENVIRONMENT'},
      ),
      location: basesLocation,
      store: remembering(),
    );
    final change = bases(app).serverAdminPasswordButton;
    expect(change.isEnabled, isFalse);
    expect(change.tooltip, contains('OBLIK_SERVER_ADMIN_PASSWORD'));
  });

  testWidgets('a server of the operator without the password: a new base, '
      'the reset and the deletion are disabled with the reason', (
    tester,
  ) async {
    final rpc = serverRpc(serverAdmin: serverAdminUnavailable);
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final list = bases(app);
    const reason =
        'Пароль адміністратора програми ще не задано. Його задає оператор '
        'сервера: змінною оточення OBLIK_SERVER_ADMIN_PASSWORD або командою '
        '«ledgerd server set-admin-password» на машині сервера';
    expect(list.serverAdminBar, showsText(reason));
    expect(list.newButton.isEnabled, isFalse);
    expect(list.newButton.tooltip, contains(reason));
    for (final id in ['reset', 'markDeletion']) {
      final command = await list.command(id);
      expect(command.enabled, isFalse);
      expect(command.reason, contains(reason));
    }
    expect(list.serverJournalButton.isEnabled, isFalse);
    expect(list.serverAdminEnterButton.isEnabled, isFalse);
    // «Увійти» into a database is not a server action.
    expect(list.chooseButton.isEnabled, isTrue);

    // Ins and Del say why, not silently.
    await list.keys.insertRow();
    expect(app.screen.snackMessages.join(), contains('ще не задано'));
    expect(app.screen.first(FirstRunWizardHarness.kind), isNotShown);
    await list.keys.deleteRow();
    expect(app.screen.confirmByNameDialog, isNotShown);
    expect(rpc.count('infobase.delete'), 0);
  });

  testWidgets('«Створити базу…» (Ins) is the steps of the first start with '
      '«Назад» (Esc) to the list; the password of the administrator is the '
      'first step when it is not held', (tester) async {
    final rpc = serverRpc()
      ..onValue('infobase.create', {
        'id': 'nova-baza-5e6f',
        'token': 'nova-baza-5e6f.secret-first',
        'session': {
          'id': 'sess-first',
          'base': {'id': 'nova-baza-5e6f', 'name': 'Друга демо'},
          'user': {'id': 'u-first', 'name': 'Тестувальник'},
          'since': '2026-10-30T08:00:00.000Z',
        },
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final list = bases(app);
    var screen = await list.newBase();
    expect(screen.backButton, isShown);
    // Not the first start: the counter names what is being made.
    expect(screen.counter, showsText('Нова база · Крок 1 з 4'));
    await screen.back();
    expect(list.row(demoBase), isShown);
    await list.keys.insertRow();
    screen = app.screen.first(FirstRunWizardHarness.kind);
    await screen.keys.escape();
    expect(list.row(demoBase), isShown);
    expect(rpc.count('infobase.create'), 0);

    screen = await list.newBase();
    expect(screen.step, 'admin');
    expect(screen.adminRepeat, isNotShown);
    await screen.adminPassword.enterText('wrong1');
    await screen.next();
    expect(
      screen.adminPassword.errorText,
      'Неправильний пароль адміністратора програми',
    );
    await screen.adminPassword.enterText('admin123');
    await screen.next();
    await screen.openDemoOptions();
    await screen.baseName.enterText('Друга демо');
    await screen.next();
    await screen.fillUser('Тестувальник', 'секрет1');
    await screen.create();
    final params = rpc.lastParams('infobase.create');
    expect(params['name'], 'Друга демо');
    expect(params['serverPassword'], 'admin123');
    expect(params['firstUser'], {
      'name': 'Тестувальник',
      'password': 'секрет1',
    });
    expect(
      app.store.getString(AuthStoreKeys.lastBase(testServer)),
      'nova-baza-5e6f',
    );
    expect(app.location, '/');
  });

  testWidgets('while the server upgrades a base or closes its months again '
      'after an update, the list asks it again after a pause and shows the '
      'progress; once done it stops asking (UX6)', (tester) async {
    JsonMap upgrade(JsonMap? state) => {
      ...registry(),
      'bases': [
        {...asJsonMap((registry()['bases']! as List).first), 'upgrade': ?state},
        (registry()['bases']! as List).last,
      ],
    };
    final answers = [
      upgrade({
        'state': 'UPGRADING',
        'message': 'База оновлюється після оновлення програми',
      }),
      upgrade({
        'state': 'RECLOSING',
        'message':
            'Програма перезакриває місяці після оновлення: закрито травень '
            '2025 (2 з 19)',
        'months': 19,
        'done': 2,
      }),
      upgrade({
        'state': 'DONE',
        'message': 'Програма перезакрила місяці після оновлення: 19',
        'reclosed': ['2025-04'],
      }),
    ];
    var calls = 0;
    final rpc = serverRpc()
      ..on(
        'infobase.list',
        (_) => answers[(calls++).clamp(0, answers.length - 1)],
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final list = bases(app);
    expect(
      list.rowSays(demoBase, 'оновлюється після оновлення програми'),
      isTrue,
    );
    expect(list.upgradeNotice.tone, StatusTone.info);
    final before = calls;
    await tester.pump(basesUpgradePollPause);
    await list.settle();
    expect(calls, before + 1, reason: 'asked again after the pause');
    expect(
      list.rowSays(demoBase, 'перезакриває місяці після оновлення'),
      isTrue,
    );
    expect(list.upgradeNotice.message, contains('(2 з 19)'));
    await tester.pump(basesUpgradePollPause);
    await list.settle();
    expect(list.rowSays(demoBase, 'після оновлення'), isFalse);
    expect(list.upgradeNotice, isNotShown);
    final done = calls;
    await tester.pump(basesUpgradePollPause * 3);
    await list.settle();
    expect(calls, done, reason: 'nothing runs: the list is not asked again');
  });

  testWidgets('a base whose months the server left to the accountant says '
      'which month, why and what to do (UX6)', (tester) async {
    const reason =
        'ТОВ «Приклад Трейд», жовтень 2026: норма «Мінімальна заробітна плата '
        '(місячна)», яку брали розрахунки за жовтень 2026, має власні версії '
        'бухгалтера. Програма перезакрила місяці по вересень 2026 включно, а '
        'жовтень 2026 і пізніші лишила відкритими: перевірте їх і закрийте в '
        '«Закритті періоду»';
    final reg = {
      ...registry(),
      'bases': [
        {
          ...asJsonMap((registry()['bases']! as List).first),
          'upgrade': {
            'state': 'DONE',
            'message':
                'Програма перезакрила місяці після оновлення: 3; решту лишила '
                'бухгалтерові',
            'reclosed': ['2026-07', '2026-08', '2026-09'],
            'left': [reason],
          },
        },
        (registry()['bases']! as List).last,
      ],
    };
    var calls = 0;
    final rpc = serverRpc()
      ..on('infobase.list', (_) {
        calls++;
        return reg;
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final list = bases(app);
    expect(list.rowSays(demoBase, 'місяці лишено бухгалтерові'), isTrue);
    final notice = list.upgradeNotice;
    expect(notice.tone, StatusTone.warning);
    expect(notice.message, contains('лишено бухгалтерові'));
    expect(notice.details.first, reason);
    expect(notice.details.last, startsWith('Що зробити: увійдіть у базу'));
    // Nothing is running, so the list is requested once.
    final once = calls;
    await tester.pump(basesUpgradePollPause * 2);
    expect(calls, once);
    // Another database has no notice.
    await list.select(ownBase);
    expect(list.upgradeNotice, isNotShown);
  });

  test('describeBase: the day a base was opened is the day of the person, '
      'not of UTC', () {
    final midnight = DateTime(2026, 12, 23, 0, 40);
    final base = BaseInfo.fromJson({
      'id': 'b',
      'name': 'ФОП Коваль',
      'lastOpenedAt': midnight
          .subtract(const Duration(minutes: 5))
          .toUtc()
          .toIso8601String(),
    });
    expect(describeBase(base, now: midnight), contains('відкрито сьогодні'));
  });

  test('describeBase', () {
    final now = DateTime(2026, 3, 20, 12);
    final base = BaseInfo.fromJson(
      asJsonMap((registry()['bases']! as List).first),
    );
    expect(
      describeBase(base, now: now),
      'демо 2025 · відкрито сьогодні · 12,4 МБ',
    );
    final own = BaseInfo.fromJson(
      asJsonMap((registry()['bases']! as List).last),
    );
    expect(describeBase(own, now: now), 'власна · відкрито 17.03.2026');
    // After a program update the server upgrades the databases in the
    // background, and the list says so instead of «не дозаповнено».
    final upgrading = BaseInfo.fromJson({
      'id': 'b9',
      'name': 'Демо',
      'template': 'demo_trade',
      'seeding': {
        'volume': 'FULL',
        'from': '2025-01',
        'through': '2026-11-23',
        'cursor': '2026-11-23',
        'complete': false,
        'months': 23,
        'monthsDone': 23,
      },
      'upgrade': {'state': 'UPGRADING', 'message': '—'},
    });
    expect(
      describeBase(upgrading, now: now),
      'демо, повний обсяг · оновлюється після оновлення програми',
    );
    // Months the server left to the accountant are reported instead of «не
    // дозаповнено».
    final left = BaseInfo.fromJson({
      ...asJsonMap((registry()['bases']! as List).first),
      'seeding': seeding(cursor: '2025-03-31', done: 3),
      'upgrade': {
        'state': 'DONE',
        'message': 'Програма перезакрила місяці після оновлення: 3',
        'left': ['ТОВ «Приклад Трейд», жовтень 2026: норма …'],
      },
    });
    expect(left.monthsLeft, isTrue);
    expect(
      describeBase(left, now: now),
      'демо, повний обсяг · місяці лишено бухгалтерові · відкрито сьогодні · '
      '12,4 МБ',
    );
    expect(confirmMatchesName('  моя тестова тов ', 'Моя тестова ТОВ'), isTrue);
    expect(confirmMatchesName('Моя тестова', 'Моя тестова ТОВ'), isFalse);
  });

  test('a base with volume describes its volume and an unfinished seeding', () {
    final b = BaseInfo.fromJson({
      'id': 'x',
      'name': 'X',
      'template': 'demo_trade',
      'seeding': seeding(cursor: '2025-01-31', done: 1),
    });
    expect(b.seedingUnfinished, isTrue);
    expect(
      describeBase(b, now: DateTime(2026, 11, 17)),
      'демо, повний обсяг · не дозаповнено',
    );
    expect(
      b.seeding!.progressText,
      'Заповнення демо-даних: січень 2025 (1 з 3)',
    );
    expect(b.seeding!.fraction, closeTo(1 / 3, 1e-9));
  });

  test('a step that stops inside a month shows its day or its closing', () {
    final day = BaseSeeding.fromJson(seeding(cursor: '2025-02-14', done: 1));
    expect(
      day.progressText,
      'Заповнення демо-даних: лютий 2025, день 14 з 28 (1 з 3)',
    );
    expect(day.fraction, closeTo((1 + 14 / 28) / 3, 1e-9));
    final closing = BaseSeeding.fromJson({
      ...seeding(cursor: '2025-02-28', done: 1),
      'monthEnd': true,
    });
    expect(closing.monthEnd, isTrue);
    expect(
      closing.progressText,
      'Заповнення демо-даних: лютий 2025, закриття місяця (1 з 3)',
    );
    expect(closing.fraction, closeTo((1 + 0.95) / 3, 1e-9));
    // An answer without the field (a server before the day steps).
    final whole = BaseSeeding.fromJson(seeding(cursor: '2025-02-28', done: 2));
    expect(whole.monthEnd, isFalse);
    expect(whole.progressText, 'Заповнення демо-даних: лютий 2025 (2 з 3)');
    expect(whole.fraction, closeTo(2 / 3, 1e-9));
  });

  firstRunTests();
  typedIntoDialogTests();
}

/// Tests what is typed immediately after a click opens a dialog with a text
/// field: the field takes the keyboard with the first frame of the dialog, and
/// on the web with the semantics tree on the browser's input becomes the
/// field's own later still. «abc12345» typed immediately after «Скинути…» would
/// be lost or become «bc12345». A password of a dialog stays out of this.
void typedIntoDialogTests() {
  BasesManagerHarness bases(TestApp app) =>
      app.harness(BasesManagerHarness.kind);

  /// [web] means a browser with the semantics tree on: no text input of the
  /// page has the DOM focus yet, so the browser types nothing for a key by
  /// itself; otherwise it is the desktop client (Linux), which types every key
  /// the client leaves into the field with the keyboard.
  void platform({required bool web}) {
    refKeepsTypedKeys = web;
    addTearDown(() => refKeepsTypedKeys = kIsWeb);
    final hasFocus = browserTextFieldHasFocus;
    browserTextFieldHasFocus = () => !web;
    addTearDown(() => browserTextFieldHasFocus = hasFocus);
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
  }

  for (final web in [true, false]) {
    final where = web ? 'the web' : 'the desktop';

    testWidgets('$where: a click on «Скинути…» and the name at once — every '
        'key is in «Назва бази»', (tester) async {
      platform(web: web);
      final app = await pumpApp(
        tester,
        serverRpc(),
        location: basesLocation,
        store: remembering(),
      );
      final list = bases(app);
      await list.select(ownBase);
      await (await list.moreCommands.open()).chooseWithoutSettle('reset');
      await list.keys.typeAsTheBrowserAtOnce('abc12345');
      final reset = app.screen.first(ResetBaseDialogHarness.kind);
      expect(reset.nameField.text, 'abc12345');
      debugDefaultTargetPlatformOverride = null;
    });

    // A dialog's password stays out of the typed buffer (the exception is for
    // the login screen only): what is typed before its field has the keyboard
    // is dropped, so a password is never sent incomplete.
    testWidgets('$where: a click on «Увійти як адміністратор програми» and '
        'the password at once — dropped, nothing is checked', (tester) async {
      platform(web: web);
      final rpc = serverRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: basesLocation,
        store: remembering(),
      );
      final list = bases(app);
      final checks = rpc.count('server.journal.list');
      await list.serverAdminEnterButton.tapWithoutSettle();
      await list.keys.typeAsTheBrowserAtOnce('admin123⏎');
      final dialog = ServerPasswordDialogHarness.on(app.screen);
      expect(dialog, isShown);
      expect(dialog.passwordField.text, '');
      expect(rpc.count('server.journal.list'), checks);
      // Typed once the field has the keyboard, the password is checked.
      await dialog.enter('admin123');
      expect(dialog, isNotShown);
      expect(
        list.serverAdminBar,
        showsTextContaining('Ви ввійшли як адміністратор програми'),
      );
      debugDefaultTargetPlatformOverride = null;
    });
  }
}

/// The steps of a new database, both from an empty registry and from «Створити
/// базу…» of the list. The test server has no users, so there is no first user
/// and no program administrator password to ask for, and the ready-made company
/// or the name of one's own is the last step.
void firstRunTests() {
  FirstRunWizardHarness firstRun(TestApp app) =>
      app.screen.first(FirstRunWizardHarness.kind);

  /// Opens «Створити базу…» from the database list.
  Future<FirstRunWizardHarness> newBase(TestApp app) =>
      app.harness(BasesManagerHarness.kind).newBase();

  testWidgets('a full demo base is created by default and its months are '
      'filled step by step in the background', (tester) async {
    final steps = [
      seeding(cursor: '2025-01-31', done: 1),
      seeding(cursor: '2025-02-28', done: 2),
      seeding(cursor: '2025-03-31', done: 3, complete: true),
    ];
    final rpc =
        growingRpc(null, {
            'id': 'nova-baza-5e6f',
            'seeding': seeding(cursor: '2024-12-31', done: 0),
          })
          ..onValue('infobase.template.list', volumeTemplates)
          ..on('infobase.demo.extend', (_) => {'seeding': steps.removeAt(0)});
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final screen = await newBase(app);
    await screen.openDemoOptions();
    await screen.baseName.enterText('Повна демо');
    // «Повний» is chosen: there is no year, and what the database will hold is
    // shown instead.
    expect(screen.options.volume.value, DemoVolume.full);
    expect(screen.options.volume.labels, [
      'Повний (кілька років, тисячі документів)',
      'Короткий приклад',
    ]);
    expect(screen.options.year, isNotShown);
    expect(screen.options.volumeLabel, isShown);
    expect(
      screen.options,
      showsTextContaining('З січня 2025 року: 2 закриті місяці'),
    );
    await screen.create();
    expect(rpc.lastParams('infobase.create'), {
      'name': 'Повна демо',
      'template': 'demo_trade',
      'volume': 'FULL',
    });
    expect(rpc.count('infobase.demo.extend'), 3);
    expect(rpc.lastParams('infobase.demo.extend'), {'id': 'nova-baza-5e6f'});
    // The creation is reported first; the outcome of the filling follows it.
    expect(
      app.screen,
      showsTextContaining('Базу «Повна демо» створено. Демо-дані заповнюються'),
    );
    expect(app.location, '/');
    expect(app.store.getString(StoreKeys.period), '2025-03');
  });

  testWidgets('«Короткий приклад» creates the story of the chosen year', (
    tester,
  ) async {
    final rpc = growingRpc()
      ..onValue('infobase.template.list', volumeTemplates);
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final screen = await newBase(app);
    await screen.openDemoOptions();
    await screen.baseName.enterText('Коротка демо');
    await screen.options.chooseVolume(DemoVolume.off);
    expect(screen.options.year, isShown);
    expect(screen.options.volumeLabel, isNotShown);
    await screen.create();
    expect(rpc.lastParams('infobase.create'), {
      'name': 'Коротка демо',
      'template': 'demo_trade',
      'year': 2025,
    });
    expect(rpc.count('infobase.demo.extend'), 0);
  });

  testWidgets('«Зупинити» ends the filling after the step that runs; the '
      'base stays unfinished', (tester) async {
    final step = Completer<Object?>();
    final rpc =
        growingRpc(null, {
            'id': 'nova-baza-5e6f',
            'seeding': seeding(cursor: '2024-12-31', done: 0),
          })
          ..onValue('infobase.template.list', volumeTemplates)
          ..on('infobase.demo.extend', (_) => step.future);
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final screen = await newBase(app);
    await screen.openDemoOptions();
    await screen.baseName.enterText('Повна демо');
    await screen.createButton.tapWithoutSettle();
    // The database is created and opened: it is filled in the background (the
    // strip of the shell) while the accountant is already in it.
    for (var i = 0; i < 10; i++) {
      await app.screen.pump(const Duration(milliseconds: 50));
    }
    expect(app.location, '/');
    final strip = app.screen.demoFill;
    expect(strip.notice, isShown);
    expect(
      strip.notice,
      showsTextContaining(
        'База «Повна демо»: заповнення демо-даних: довідники й залишки (0 з 3)',
      ),
    );
    await strip.stopButton.tapWithoutSettle();
    await app.screen.pump();
    expect(strip.notice, showsTextContaining('зупиняю'));
    step.complete({'seeding': seeding(cursor: '2025-01-31', done: 1)});
    await app.screen.settle();
    // The filling and «Зупинити»: the server cancels the task of the filling
    // after the step that runs.
    expect(rpc.count('infobase.demo.extend'), 2);
    expect(rpc.lastParams('infobase.demo.extend'), {
      'id': 'nova-baza-5e6f',
      'stop': true,
    });
    expect(strip.notice, showsTextContaining('зупинено'));
    // The creation is reported first.
    expect(app.screen, showsTextContaining('Базу «Повна демо» створено'));
  });

  // A database of a template already exists; a new database of the same
  // template under a new name must be created with that name, never with the
  // template's.
  testWidgets('the typed name stays when the template is chosen after it: a '
      'second base of one template gets it', (tester) async {
    final rpc = growingRpc()..onValue('infobase.template.list', twoTemplates);
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final screen = await newBase(app);
    await screen.openDemoOptions();
    await screen.baseName.enterText('Друга торгівля');
    await screen.chooseCompany('demo_it_diia');
    await screen.chooseCompany('demo_trade');
    expect(screen.baseName.text, 'Друга торгівля');
    await screen.create();
    expect(rpc.lastParams('infobase.create'), {
      'name': 'Друга торгівля',
      'template': 'demo_trade',
      'year': 2025,
    });
  });

  testWidgets('an empty name of a demo base takes the template\'s, numbered '
      'past a base that has it; a taken name is refused under the field', (
    tester,
  ) async {
    final rpc = growingRpc()..onValue('infobase.template.list', twoTemplates);
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final screen = await newBase(app);
    await screen.openDemoOptions();
    // A database in the registry is already named «Демо: ТОВ «Приклад Трейд»
    // (торгівля)», so the offered name is numbered.
    expect(
      screen.baseName.hintText,
      'Демо: ТОВ «Приклад Трейд» (торгівля) (2)',
    );
    await screen.chooseCompany('demo_it_diia');
    expect(screen.baseName.hintText, 'Демо: ТОВ «Приклад Софт» (IT)');
    expect(screen.baseName.text, '');

    // Case and spaces do not make a name new (registry::name_key).
    await screen.baseName.enterText('  моя   тестова тов ');
    await screen.create();
    expect(
      screen.baseName.errorText,
      'База з назвою «моя   тестова тов» уже є. Оберіть іншу назву',
    );
    expect(rpc.count('infobase.create'), 0);

    await screen.baseName.enterText('');
    await screen.chooseCompany('demo_trade');
    await screen.create();
    expect(rpc.lastParams('infobase.create'), {
      'name': 'Демо: ТОВ «Приклад Трейд» (торгівля) (2)',
      'template': 'demo_trade',
      'year': 2025,
    });
  });

  testWidgets('a new base from the keyboard: Ins, ↑ from the own company to '
      'the ready ones, Enter, Enter on the company', (tester) async {
    final rpc = growingRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    await app.harness(BasesManagerHarness.kind).keys.insertRow();
    final screen = firstRun(app);
    expect(screen.step, 'start');
    // A user who already has a database more often comes to create one for
    // their own company.
    expect(screen.ownCard.hasFocus, isTrue);
    await screen.keys.arrowUp();
    expect(screen.demoCard.hasFocus, isTrue);
    await screen.keys.enter();
    expect(screen.step, 'demo');
    await screen.keys.enter();
    expect(rpc.lastParams('infobase.create'), {
      'name': 'Демо: ТОВ «Приклад Трейд» (торгівля) (2)',
      'template': 'demo_trade',
      'year': 2025,
    });
  });

  testWidgets('a new empty base starts in the current month, not in the '
      'period of the base opened before (З-17, Q-28)', (tester) async {
    final rpc = growingRpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(demoBase, '2025-12'),
    );
    // The name of the company, an empty database, «Нова організація».
    final screen = await newBase(app);
    await screen.startOwn();
    await screen.companyName.enterText('ТОВ Нова');
    await screen.create();
    expect(rpc.lastParams('infobase.create'), {
      'name': 'ТОВ Нова',
      'template': 'empty',
    });
    expect(app.location, '/setup');
    // The business date of `system.info.get` is 20.03.2026.
    expect(app.store.getString(StoreKeys.period), '2026-03');
    expect(app.screen, showsText('Березень 2026'));
  });

  testWidgets('an empty registry shows the first start; a ready company is '
      'created and opened', (tester) async {
    final rpc = growingRpc({'bases': <Object?>[]});
    final app = await pumpApp(tester, rpc, location: '/', store: remembering());
    expect(app.location, startsWith('/login'));
    final screen = firstRun(app);
    expect(screen.counter, showsText('Крок 1 з 2'));
    // Nowhere to go back to.
    expect(screen.backButton, isNotShown);
    await screen.startDemo();
    // Every company is shown; those of unimplemented modules are inactive
    // with the reason, and tapping them selects nothing.
    expect(screen.company('demo_trade'), isShown);
    expect(screen.company('demo_production'), isShown);
    expect(screen, showsText('Буде в наступній версії', times: null));
    await screen.chooseCompany('demo_production');
    expect(screen.chosenCompany, 'demo_trade');
    await screen.create();
    expect(rpc.lastParams('infobase.create'), {
      'name': 'Демо: ТОВ «Приклад Трейд» (торгівля)',
      'template': 'demo_trade',
      'year': 2025,
    });
    expect(
      app.store.getString(AuthStoreKeys.lastBase(testServer)),
      'nova-baza-5e6f',
    );
    expect(app.location, '/');
    expect(app.store.getString(StoreKeys.period), '2025-12');
  });

  // The first start once offered only the short example.
  testWidgets(
    'the first start of an empty registry offers «Повний»: the base is '
    'created with volume and filled in the background',
    (tester) async {
      final steps = [
        seeding(cursor: '2025-02-28', done: 2),
        seeding(cursor: '2025-03-31', done: 3, complete: true),
      ];
      final rpc =
          growingRpc(
              {'bases': <Object?>[]},
              {
                'id': 'nova-baza-5e6f',
                'seeding': seeding(cursor: '2024-12-31', done: 0),
              },
            )
            ..onValue('infobase.template.list', volumeTemplates)
            ..on('infobase.demo.extend', (_) => {'seeding': steps.removeAt(0)});
      final app = await pumpApp(
        tester,
        rpc,
        location: '/',
        store: remembering(null),
      );
      final screen = firstRun(app);
      await screen.openDemoOptions();
      expect(screen.options.volume.value, DemoVolume.full);
      expect(screen.options.year, isNotShown);
      await screen.create();
      expect(rpc.lastParams('infobase.create'), {
        'name': 'Демо: ТОВ «Приклад Трейд» (торгівля)',
        'template': 'demo_trade',
        'volume': 'FULL',
      });
      expect(rpc.count('infobase.demo.extend'), 2);
      expect(rpc.lastParams('infobase.demo.extend'), {'id': 'nova-baza-5e6f'});
      expect(app.location, '/');
      expect(app.store.getString(StoreKeys.period), '2025-03');
    },
  );

  testWidgets('without bases every page of the shell leads to the first '
      'start on the login screen; the help stays open', (tester) async {
    final rpc = growingRpc({'bases': <Object?>[]});
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents',
      store: remembering(null),
    );
    expect(app.location, '/login');
    expect(firstRun(app), isShown);
    expect(app.screen.sideNavigation, isNotShown);
    final help = await pumpApp(
      tester,
      growingRpc({'bases': <Object?>[]}),
      location: '/help',
      store: remembering(null),
    );
    expect(help.location, '/help');
  });

  testWidgets('the first run: «Назва бази» offers the template\'s name; a '
      'typed one is kept when the template changes and names the base', (
    tester,
  ) async {
    final rpc = growingRpc({'bases': <Object?>[]})
      ..onValue('infobase.template.list', twoTemplates);
    final app = await pumpApp(tester, rpc, location: '/', store: remembering());
    final screen = firstRun(app);
    await screen.openDemoOptions();
    expect(screen.baseName.hintText, 'Демо: ТОВ «Приклад Трейд» (торгівля)');
    await screen.chooseCompany('demo_it_diia');
    expect(screen.baseName.hintText, 'Демо: ТОВ «Приклад Софт» (IT)');
    await screen.baseName.enterText('Моя демо-база');
    await screen.chooseCompany('demo_trade');
    expect(screen.baseName.text, 'Моя демо-база');
    await screen.create();
    expect(rpc.lastParams('infobase.create'), {
      'name': 'Моя демо-база',
      'template': 'demo_trade',
      'year': 2025,
    });
  });

  testWidgets('one\'s own company with an empty registry: an empty base of its '
      'name, then «Нова організація» that knows the name', (tester) async {
    final rpc = growingRpc({'bases': <Object?>[]});
    final app = await pumpApp(tester, rpc, location: '/', store: remembering());
    final screen = firstRun(app);
    await screen.startOwn();
    await screen.companyName.enterText('ТОВ «Сонях»');
    await screen.create();
    expect(rpc.lastParams('infobase.create'), {
      'name': 'ТОВ «Сонях»',
      'template': 'empty',
    });
    expect(
      app.store.getString(AuthStoreKeys.lastBase(testServer)),
      'nova-baza-5e6f',
    );
    expect(app.location, '/setup');
  });

  testWidgets('the demo year starts at the template\'s default year; the '
      'current year shows its months and opens on its last one', (
    tester,
  ) async {
    final rpc = growingRpc()
      ..onValue('infobase.template.list', [
        {
          'code': 'demo_trade',
          'label': 'ТОВ «Приклад Трейд» (торгівля)',
          'available': true,
          'years': [2025, 2026],
          'defaultYear': 2025,
          'workingPeriodHint': '2025-12',
          'periods': [
            {
              'year': 2025,
              'from': '2025-01',
              'to': '2025-12',
              'partial': false,
              'workingPeriodHint': '2025-12',
              'label': '2025 рік: усі 12 місяців закрито',
            },
            {
              'year': 2026,
              'from': '2026-01',
              'to': '2026-09',
              'partial': true,
              'workingPeriodHint': '2026-09',
              'label': '2026 рік: січень–вересень',
            },
          ],
        },
      ]);
    final app = await pumpApp(
      tester,
      rpc,
      location: basesLocation,
      store: remembering(),
    );
    final screen = await newBase(app);
    await screen.openDemoOptions();
    await screen.baseName.enterText('Поточний рік');
    final year = screen.options.year;
    // The last finished year, not the last offered one.
    expect(year, showsText('2025'));
    expect(screen, showsText('2025 рік: усі 12 місяців закрито'));
    await year.choose('2026');
    expect(screen, showsText('2026 рік: січень–вересень'));
    await screen.create();
    expect(rpc.lastParams('infobase.create'), {
      'name': 'Поточний рік',
      'template': 'demo_trade',
      'year': 2026,
    });
    // The working period is the last seeded month of the current year.
    expect(app.store.getString(StoreKeys.period), '2026-09');
  });

  test('a template of infobase.template.list with the default year and the '
      'periods', () {
    final t = DemoTemplate.fromJson({
      'code': 'demo_trade',
      'label': 'Трейд',
      'years': [2025, 2026],
      'defaultYear': 2025,
      'workingPeriodHint': '2025-12',
      'periods': [
        {
          'year': 2026,
          'from': '2026-01',
          'to': '2026-09',
          'partial': true,
          'workingPeriodHint': '2026-09',
          'label': '2026 рік: січень–вересень',
        },
      ],
    });
    expect(t.initialYear, 2025);
    expect(t.periodOf(2026)?.partial, isTrue);
    expect(t.periodOf(2026)?.to, '2026-09');
    expect(t.periodOf(2025), isNull);
    expect(t.workingPeriodFor(2026).toString(), '2026-09');
    expect(t.workingPeriodFor(2025).toString(), '2025-12');
    // An older server sends no default year, so the last offered one is used.
    const old = DemoTemplate(code: 'x', label: 'x', years: [2025, 2026]);
    expect(old.initialYear, 2026);
    const none = DemoTemplate(code: 'y', label: 'y');
    expect(none.initialYear, isNull);
  });

  test('working period of a template', () {
    const t = DemoTemplate(code: 'x', label: 'x', workingPeriodHint: '2025-12');
    expect(t.workingPeriodFor(2025).toString(), '2025-12');
    expect(t.workingPeriodFor(2027).toString(), '2027-12');
    const none = DemoTemplate(code: 'y', label: 'y');
    expect(none.workingPeriodFor(2026).toString(), '2026-12');
  });
}

/// Two available templates of `infobase.template.list`.
final twoTemplates = [
  {
    'code': 'demo_trade',
    'label': 'ТОВ «Приклад Трейд» (торгівля)',
    'available': true,
    'years': [2025],
    'defaultYear': 2025,
  },
  {
    'code': 'demo_it_diia',
    'label': 'ТОВ «Приклад Софт» (IT)',
    'available': true,
    'years': [2026],
    'defaultYear': 2026,
  },
];

/// The seeding of a demo database with volume over three months.
JsonMap seeding({
  required String cursor,
  required int done,
  bool complete = false,
}) => {
  'volume': 'FULL',
  'from': '2025-01',
  'through': '2025-03',
  'cursor': cursor,
  'complete': complete,
  'months': 3,
  'monthsDone': done,
  'image': false,
};

/// The trading template with a database with volume.
final volumeTemplates = [
  {
    'code': 'demo_trade',
    'label': 'ТОВ «Приклад Трейд» (торгівля)',
    'available': true,
    'years': [2025],
    'defaultYear': 2025,
    'volume': {
      'from': '2025-01',
      'through': '2025-03',
      'workingPeriodHint': '2025-03',
      'label':
          'З січня 2025 року: 2 закриті місяці, березень відкритий до 30.03.2025; '
          'близько 1920 документів',
      'estimate': {'documents': 1920, 'months': 3},
      'image': false,
    },
  },
];

/// The registry with a database whose seeding was interrupted.
JsonMap withUnfinished() {
  final r = registry();
  return {
    ...r,
    'bases': [
      ...(r['bases']! as List),
      {
        'id': 'nova-baza-5e6f',
        'name': 'Повна демо',
        'template': 'demo_trade',
        'seeding': seeding(cursor: '2025-01-31', done: 1),
      },
    ],
  };
}
