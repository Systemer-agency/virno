// Tests «Адміністрування → Ця база» (`/admin/base`), the database this client
// works in: «Перейменувати…» (F2), «Копія…», «Резервні копії…», «Дозаповнити
// демо-дані», «Вийти й обрати іншу базу» and its reset; every action uses the
// session in the database. The list of databases is on the login screen
// (`bases_manager_test.dart`).
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/auth/auth_controller.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import '../bases_manager/bases_manager_harness.dart';
import '../bases_manager/bases_manager_test.dart'
    show basesRpc, remembering, seeding, withUnfinished;
import 'base_page_harness.dart';

const _other = 'insha-baza-9d8e';

/// Анна is signed in to [baseId]; the registry has her database and [_other]; a
/// rename changes the name the registry gives.
FakeRpc _signedIn() {
  var name = 'ТОВ «Приклад Трейд»';
  return withAuth(basesRpc(), signedIn: annaId)
    ..on(
      'infobase.list',
      (_) => {
        'dataDir': '~/.local/share/virno',
        'bases': [
          {
            'id': baseId,
            'name': name,
            'template': 'demo_trade',
            'templateYear': 2025,
          },
          {'id': _other, 'name': 'Стара база', 'template': 'empty'},
        ],
      },
    )
    ..on('infobase.rename', (p) {
      name = p['name'].toString();
      return <String, Object?>{};
    })
    ..onValue('infobase.copy', {'id': 'kopiia-7a8b'});
}

Map<String, String> get _store => {
  'session.period': '2026-03',
  AuthStoreKeys.lastBase(testServer): baseId,
  AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$annaId',
};

void main() {
  BasePageHarness page(TestApp app) => app.harness(BasePageHarness.kind);

  testWidgets('the open base: its name, what it is, its commands and its '
      'reset; nothing of the other bases', (tester) async {
    final app = await pumpApp(
      tester,
      _signedIn(),
      location: '/admin/base',
      store: _store,
    );
    final p = page(app);
    expect(p.page, showsText('Ця база'));
    expect(p.name, 'ТОВ «Приклад Трейд»');
    expect(p.baseDescription, startsWith('демо 2025'));
    expect(
      p.actionLine.actionIds,
      containsAllInOrder(['rename', 'copy', 'backups', 'leave']),
    );
    expect(p.card, hidesText('Стара база'));
    expect(p.card, showsTextContaining('на екрані входу'));
    expect(p.resetCard.resetButton, isShown);
    // There are no server actions here: no new database, no deletion.
    expect(p.card, hidesText('Створити базу…'));
    expect(p.card, hidesText('Видалити…'));
  });

  testWidgets('«Перейменувати…» (F2) refuses a name another base has; the '
      'new name is in the top bar at once', (tester) async {
    final rpc = _signedIn();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/admin/base',
      store: _store,
    );
    final p = page(app);
    await p.keys.edit();
    final dialog = app.screen.baseNameDialog;
    expect(dialog.name.text, 'ТОВ «Приклад Трейд»');
    await dialog.name.enterText('стара  база');
    await dialog.ok();
    expect(
      dialog.name.errorText,
      'База з назвою «стара  база» уже є. Оберіть іншу назву',
    );
    expect(rpc.count('infobase.rename'), 0);
    await dialog.name.enterText('ТОВ «Приклад Трейд» 2026');
    await dialog.ok();
    expect(rpc.lastParams('infobase.rename'), {
      'id': baseId,
      'name': 'ТОВ «Приклад Трейд» 2026',
    });
    expect(p.name, 'ТОВ «Приклад Трейд» 2026');
    final menu = await app.shell.openAppMenu();
    expect(menu.labels, contains('База: ТОВ «Приклад Трейд» 2026'));
  });

  testWidgets('«Копія…» offers a free name and refuses a taken one; the copy '
      'is entered from the login screen', (tester) async {
    final rpc = _signedIn();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/admin/base',
      store: _store,
    );
    await page(app).copyButton.tap();
    final dialog = app.screen.baseNameDialog;
    expect(dialog.name.text, 'ТОВ «Приклад Трейд» (копія)');
    await dialog.name.enterText('Стара база');
    await dialog.ok();
    expect(dialog.name.errorText, contains('уже є'));
    await dialog.name.enterText('Копія для експерименту');
    await dialog.ok();
    expect(rpc.lastParams('infobase.copy'), {
      'id': baseId,
      'name': 'Копія для експерименту',
    });
    expect(app.screen, showsTextContaining('оберіть її на екрані входу'));
    // The open database stays.
    expect(app.location, '/admin/base');
  });

  testWidgets('backups: make one now, restore after the name confirmation', (
    tester,
  ) async {
    final rpc = _signedIn();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/admin/base',
      store: _store,
    );
    final backups = await page(app).backups();
    expect(backups, showsText('2026-03-19_10-00-00_daily.db'));
    await backups.backupNow();
    expect(rpc.lastParams('infobase.backup.create'), {'id': baseId});
    final confirm = await backups.restore('2026-03-19_10-00-00_daily.db');
    await confirm.typeName('ТОВ «Приклад Трейд»');
    await confirm.run();
    expect(rpc.lastParams('infobase.restore'), {
      'id': baseId,
      'backup': '2026-03-19_10-00-00_daily.db',
      'confirm': 'ТОВ «Приклад Трейд»',
    });
    expect(app.location, '/');
  });

  testWidgets('backups: whether the copies are outside the server too', (
    tester,
  ) async {
    const newest = '2026-03-19_10-00-00_daily.db';
    Future<BackupsDialogHarness> dialogOf(Map<String, Object?>? offsite) async {
      final rpc = _signedIn()
        ..onValue('infobase.backup.list', {
          'id': baseId,
          'backups': [
            {'file': newest, 'createdAt': '2026-03-19T10:00:00Z'},
          ],
          'offsite': ?offsite,
        });
      await tester.pumpWidget(const SizedBox());
      final app = await pumpApp(
        tester,
        rpc,
        location: '/admin/base',
        store: _store,
      );
      return page(app).backups();
    }

    final sent = await dialogOf({'state': 'OK', 'file': newest});
    expect(sent.offsiteNotice.tone, StatusTone.success);
    expect(sent.offsiteNotice.message, endsWith('Остання там: $newest'));

    final failed = await dialogOf({'state': 'FAILED', 'file': newest});
    expect(failed.offsiteNotice.tone, StatusTone.warning);
    expect(
      failed.offsiteNotice,
      showsTextContaining('Повідомте адміністратора програми'),
    );

    // A server without such copies says nothing about them.
    expect((await dialogOf(null)).offsiteNotice, isNotShown);
    expect((await dialogOf({'state': 'OFF'})).offsiteNotice, isNotShown);
  });

  testWidgets('«Вийти й обрати іншу базу»: the session ends, the login '
      'screen opens on its list of the bases with this base marked', (
    tester,
  ) async {
    final rpc = _signedIn();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/admin/base',
      store: _store,
    );
    await page(app).leaveButton.tap();
    expect(rpc.count('auth.logout'), 1);
    expect(app.location, startsWith('/login'));
    final list = app.harness(BasesManagerHarness.kind);
    expect(list.row(_other), isShown);
    expect(list.currentMark(baseId), isShown);
    // Enter opens the login form of the marked database.
    await list.keys.enter();
    expect(app.login.submitButton, isShown);
  });

  testWidgets('«Дозаповнити демо-дані» continues an interrupted seeding of '
      'the open base in the background', (tester) async {
    final rpc = basesRpc(withUnfinished())
      ..on(
        'infobase.demo.extend',
        (_) => {
          'seeding': seeding(cursor: '2025-03-31', done: 3, complete: true),
        },
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/admin/base',
      store: remembering('nova-baza-5e6f'),
    );
    final p = page(app);
    expect(p.baseDescription, contains('не дозаповнено'));
    await p.resumeSeedingButton.tap();
    expect(rpc.lastParams('infobase.demo.extend'), {'id': 'nova-baza-5e6f'});
    expect(app.location, '/');
    expect(app.store.getString(StoreKeys.period), '2025-03');
  });

  testWidgets('a base without an unfinished seeding offers no «Дозаповнити»; '
      'a server without users offers no «Вийти»', (tester) async {
    final app = await pumpApp(
      tester,
      basesRpc(),
      location: '/admin/base',
      store: remembering('moia-testova-tov-3c4d'),
    );
    final p = page(app);
    expect(p.name, 'Моя тестова ТОВ');
    expect(p.resumeSeedingButton, isNotShown);
    expect(p.leaveButton, isNotShown);
  });

  testWidgets('development server: one base, no list; the reset stays', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), location: '/admin/base');
    final p = page(app);
    expect(p.developmentMode, showsText('Одна база'));
    expect(p.developmentMode, showsTextContaining('«demo.db»'));
    expect(p.resetCard.resetButton, isShown);
  });

  for (final window in [WindowSize.phone, const Size(1280, 700)]) {
    testWidgets('${window.width.toInt()}×${window.height.toInt()}: the '
        'commands of the base keep one line on a phone', (tester) async {
      final app = await pumpApp(
        tester,
        _signedIn(),
        location: '/admin/base',
        window: window,
        store: _store,
      );
      final line = page(app).actionLine;
      if (window == WindowSize.phone) {
        expect(line.menus, 1);
        final menu = await page(app).actionLine
            .first(ActionMoreButtonHarness.kind)
            .touchOpen();
        expect(menu.ids, containsAll(['copy', 'backups', 'leave']));
      } else {
        expect(line.menus, 0);
        expect(line.actionIds, containsAll(['rename', 'copy', 'backups']));
      }
    });
  }
}
