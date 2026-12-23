// Checks «База даних» in the settings (`BaseResetCard`): the reset requires
// typing the database name, empties the database or fills it with a demo
// company, goes through `infobase.reset` with the database registry and reports
// server errors.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/features/bases/bases_api.dart';

import '../../../core/ui/ds/dialogs/confirm_phrase/confirm_phrase_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fixtures_auth.dart' show testServer;
import '../../../support/test_app.dart';
import '../settings_fixtures.dart';
import 'base_reset_card_harness.dart';

void main() {
  group('База даних', () {
    /// «Скинути базу…» for the open database.
    Future<ResetBaseDialogHarness> openReset(TestApp app) =>
        app.harness(BaseResetCardHarness.kind).reset();

    testWidgets('reset needs the base name typed and reloads metadata', (
      tester,
    ) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: '/settings');
      final infoCalls = rpc.count('system.info.get');
      final orgCalls = rpc.count('catalog.list');

      final dialog = await openReset(app);
      expect(dialog.title, 'Скинути базу «demo.db»?');
      expect(app.screen, showsText('Скинути базу «demo.db»?'));
      expect(dialog.confirmButton.isEnabled, isFalse);
      await dialog.typeName('demo');
      expect(dialog.confirmButton.isEnabled, isFalse);
      await dialog.typeName(' DEMO.db ');
      expect(dialog.confirmButton.isEnabled, isTrue);
      await dialog.confirmButton.tap();

      expect(rpc.lastParams('system.reset'), {'seedDemo': false});
      expect(app.screen, showsText('Базу «demo.db» скинуто: вона порожня.'));
      // Server info and organizations are fetched again.
      expect(rpc.count('system.info.get'), greaterThan(infoCalls));
      expect(rpc.count('catalog.list'), greaterThan(orgCalls));
    });

    testWidgets('Ctrl+Enter in the name field resets once the name matches', (
      tester,
    ) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: '/settings');
      final dialog = await openReset(app);
      await dialog.typeName('demo');
      await dialog.keys.submit();
      expect(rpc.count('system.reset'), 0);
      expect(dialog, isShown);
      await dialog.typeName('demo.db');
      await dialog.keys.submit();
      expect(rpc.lastParams('system.reset'), {'seedDemo': false});
      expect(app.screen, showsText('Базу «demo.db» скинуто: вона порожня.'));
    });

    testWidgets(
      'the name is copied and pasted without the mouse: Tab, Enter on «Копіювати», Ctrl+V, Enter',
      (tester) async {
        final clipboard = ClipboardFake(tester);
        final rpc = settingsRpc();
        final app = await pumpApp(tester, rpc, location: '/settings');
        final dialog = await openReset(app);
        expect(dialog.phrase.phrase, 'demo.db');
        expect(dialog.nameField.hasFocus, isTrue);
        await dialog.keys.tab();
        expect(dialog.phrase.copyButton.hasFocus, isTrue);
        await dialog.keys.press(LogicalKeyboardKey.enter);
        expect(clipboard.copied, ['demo.db']);
        expect(dialog.nameField.hasFocus, isTrue);
        await dialog.keys.ctrl(LogicalKeyboardKey.keyV);
        expect(dialog.confirmButton.isEnabled, isTrue);
        await dialog.keys.submit();
        expect(rpc.lastParams('system.reset'), {'seedDemo': false});
      },
    );

    testWidgets('cancel keeps the database', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: '/settings');
      final dialog = await openReset(app);
      await dialog.typeName('demo.db');
      await dialog.dismiss();
      expect(rpc.count('system.reset'), 0);
    });

    testWidgets('reset to the demo company of the previous year moves the '
        'working period to its December', (tester) async {
      final rpc = settingsRpc();
      final app = await pumpApp(tester, rpc, location: '/settings');
      final dialog = await openReset(app);
      await dialog.chooseTemplateMode();
      expect(dialog, showsText('ТОВ «Приклад Трейд» (торгівля)'));
      // Without a registry there is nothing to fill the months with, so there
      // is no «Обсяг даних».
      expect(dialog.templates.volume, isNotShown);
      await dialog.typeName('demo.db');
      await dialog.confirmButton.tap();
      expect(rpc.lastParams('system.reset'), {'seedDemo': true, 'year': 2025});
      expect(app.store.getString('session.period'), '2025-12');
      expect(app.location, '/');
    });

    testWidgets('with the base registry the reset goes through '
        'infobase.reset and reports the backup (П4)', (tester) async {
      final rpc = settingsRpc()
        ..onValue('infobase.list', {
          'bases': [
            {
              'id': 'moia-testova-tov-1a2b',
              'name': 'Моя тестова ТОВ',
              'template': 'empty',
            },
          ],
        })
        ..onValue('infobase.reset', {
          'backup': 'backups/moia-testova-tov-1a2b/2026-03-20_10-00-00_before-reset.db',
        });
      // The open database is the one this client remembers for this server (the
      // server keeps no current database).
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings',
        store: {
          'session.period': '2026-03',
          AuthStoreKeys.lastBase(testServer): 'moia-testova-tov-1a2b',
        },
      );
      expect(
        app.harness(BaseResetCardHarness.kind).baseName,
        'Відкрита база: «Моя тестова ТОВ»',
      );
      expect(app.screen, showsText('Відкрита база: «Моя тестова ТОВ»'));
      final dialog = await openReset(app);
      await dialog.typeName('Моя тестова');
      expect(dialog.confirmButton.isEnabled, isFalse);
      // Case-insensitive, edge spaces ignored.
      await dialog.typeName('  моя тестова тов ');
      await dialog.confirmButton.tap();
      expect(rpc.lastParams('infobase.reset'), {
        'id': 'moia-testova-tov-1a2b',
        'confirm': '  моя тестова тов ',
        'mode': 'empty',
      });
      expect(rpc.count('system.reset'), 0);
      expect(app.screen, showsTextContaining('before-reset.db'));
    });

    testWidgets('a reset to a full demo base: «Обсяг даних» offers «Повний», '
        'the base is seeded live and its months are filled in the background', (
      tester,
    ) async {
      const id = 'moia-testova-tov-1a2b';
      JsonMap seeding(String cursor, int done, {bool complete = false}) => {
        'volume': 'FULL',
        'from': '2025-01',
        'through': '2025-02',
        'cursor': cursor,
        'complete': complete,
        'months': 2,
        'monthsDone': done,
        'image': false,
      };
      final steps = [
        seeding('2025-01-31', 1),
        seeding('2025-02-28', 2, complete: true),
      ];
      final rpc = settingsRpc()
        ..onValue('infobase.list', {
          'bases': [
            {
              'id': id,
              'name': 'Моя тестова ТОВ',
              'template': 'demo_trade',
              'seeding': seeding('2024-12-31', 0),
            },
          ],
        })
        ..onValue('infobase.template.list', [
          {
            'code': 'demo_trade',
            'label': 'ТОВ «Приклад Трейд» (торгівля)',
            'available': true,
            'years': [2025],
            'defaultYear': 2025,
            'volume': {
              'from': '2025-01',
              'through': '2025-02',
              'workingPeriodHint': '2025-02',
              'label': 'З січня 2025 року',
              // A prebuilt database ships, but a reset never copies it.
              'image': true,
            },
          },
        ])
        ..onValue('infobase.reset', {
          'backup': '2026-03-20_10-00-00_before-reset.db',
          'seeding': seeding('2024-12-31', 0),
        })
        ..on('infobase.demo.extend', (_) => {'seeding': steps.removeAt(0)});
      final app = await pumpApp(
        tester,
        rpc,
        location: '/settings',
        store: {
          'session.period': '2026-03',
          AuthStoreKeys.lastBase(testServer): id,
        },
      );
      final dialog = await openReset(app);
      await dialog.chooseTemplateMode();
      // The short example is the default, because a reset fills a full database
      // live.
      expect(dialog.templates.volume.value, DemoVolume.off);
      expect(dialog.templates.year, isShown);
      await dialog.templates.chooseVolume(DemoVolume.full);
      expect(dialog.templates.year, isNotShown);
      expect(dialog.templates.volumeLabel, isShown);
      expect(dialog.templates, showsTextContaining('по черзі'));
      expect(dialog.templates, hidesTextContaining('Готова база'));
      await dialog.typeName('Моя тестова ТОВ');
      await dialog.confirmButton.tap();
      expect(rpc.lastParams('infobase.reset'), {
        'id': id,
        'confirm': 'Моя тестова ТОВ',
        'mode': 'template',
        'template': 'demo_trade',
        'volume': 'FULL',
      });
      expect(rpc.count('infobase.demo.extend'), 2);
      expect(rpc.lastParams('infobase.demo.extend'), {'id': id});
      expect(app.location, '/');
      expect(app.store.getString('session.period'), '2025-02');
    });

    testWidgets('server errors of the reset are reported', (tester) async {
      final rpc = settingsRpc()
        ..onError(
          'system.reset',
          const RpcException(
            code: RpcErrorCode.businessRule,
            message: 'Модуль демо-даних не підключено',
          ),
        );
      final app = await pumpApp(tester, rpc, location: '/settings');
      final dialog = await openReset(app);
      await dialog.typeName('demo.db');
      await dialog.confirmButton.tap();
      expect(app.screen, showsText('Модуль демо-даних не підключено'));
    });
  });
}
