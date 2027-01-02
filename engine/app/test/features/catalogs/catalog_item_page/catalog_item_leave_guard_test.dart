// Tests leaving a catalog card with unsaved changes.
//
// The side menu, Ctrl+K and Alt+digit replace the route stack with
// `context.go`, so the card routes ask through `GoRoute.onExit` like «←» does,
// with «Записати і закрити» (BAS: Так / Ні / Скасувати). Without it the card's
// «Закрити без збереження?» would never run and a typed value would vanish
// without a question.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';

const _newId = '0192f000-0000-7000-8000-0000000000a9';

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('doc.list', page([]))
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on(
    'catalog.get',
    (p) => counterparties.firstWhere((c) => c['id'] == p['id']),
  )
  ..on('catalog.save', (p) {
    final item = asJsonMap(p['item']);
    return {
      ...item,
      'id': item['id'] ?? _newId,
      'isGroup': false,
      'parent': null,
      'deletionMark': false,
    };
  });

final _card = AppRoutes.catalogItem('counterparty', alphaId);
final _list = AppRoutes.catalog('counterparty');

Future<TestApp> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  String? at,
  Map<String, String> store = const {'session.period': '2026-03'},
  Size window = const Size(1600, 1000),
}) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: _list,
    store: store,
    window: window,
  );
  unawaited(app.router.push(at ?? _card));
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app;
}

const _iban = 'UA903052992990004149123456789';

Future<void> _makeDirty(TestApp app) async {
  await app.catalogItem.field('iban').enterText(_iban);
  expect(app.screen, showsTextContaining('ТОВ «Альфа» *'));
}

/// «Закрити картку?» (keys `catalog-leave-…`).
UnsavedChangesDialogHarness _dialog(TestApp app) =>
    app.screen.unsavedDialog(prefix: 'catalog-leave');

JsonMap _savedData(FakeRpc rpc) =>
    asJsonMap(asJsonMap(rpc.lastParams('catalog.save')['item'])['data']);

void main() {
  group('a changed card asks before any route change', () {
    testWidgets('the side menu: «Продовжити редагування» keeps the card', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await _open(tester, rpc);
      await _makeDirty(app);

      await app.shell.openSection('inventory');
      final dialog = _dialog(app);
      expect(dialog, isShown);
      expect(app.screen, showsText('Закрити картку?'));
      expect(
        app.screen,
        showsText(
          'Зміни в картці «Контрагент: ТОВ «Альфа»» не записано. '
          'Якщо закрити без запису, їх буде втрачено.',
        ),
      );
      expect(app.location, _card);

      await dialog.stay();
      expect(dialog, isNotShown);
      expect(app.location, _card);
      expect(app.screen, showsText(_iban));
      expect(rpc.count('catalog.save'), 0);

      // Asked again, «Закрити без запису» lets the menu go ahead.
      await app.shell.openSection('inventory');
      await dialog.discard();
      expect(dialog, isNotShown);
      expect(app.location, AppRoutes.section('inventory'));
      expect(app.catalogItem, isNotShown);
      expect(rpc.count('catalog.save'), 0);
    });

    testWidgets('«Записати і закрити» saves, then the menu goes on', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await _open(tester, rpc);
      await _makeDirty(app);

      await app.shell.openSection('inventory');
      final dialog = _dialog(app);
      // The question's button, and «Записати і закрити ▾» of the card under it:
      // one wording.
      expect(app.screen, showsText('Записати і закрити', times: 2));
      expect(dialog.saveButton.label, 'Записати і закрити');
      await dialog.saveAndClose();
      expect(rpc.count('catalog.save'), 1);
      expect(_savedData(rpc)['iban'], _iban);
      expect(app.location, AppRoutes.section('inventory'));
      expect(dialog, isNotShown);
    });

    testWidgets('«Вийти» of the strip of icons: the session goes on until the '
        'answer', (tester) async {
      final rpc = withAuth(_rpc(), signedIn: annaId);
      final app = await _open(
        tester,
        rpc,
        window: const Size(1024, 768),
        store: {
          'session.period': '2026-03',
          AuthStoreKeys.lastBase(testServer): baseId,
          AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$annaId',
        },
      );
      await _makeDirty(app);

      await app.shell.logoutButton.tap();
      final dialog = _dialog(app);
      expect(dialog, isShown);
      await dialog.stay();
      expect(rpc.count('auth.logout'), 0);
      expect(app.location, _card);
      expect(app.screen, showsText(_iban));

      await app.shell.logoutButton.tap();
      await dialog.discard();
      expect(dialog, isNotShown);
      expect(rpc.count('auth.logout'), 1);
      expect(rpc.count('catalog.save'), 0);
      expect(app.location, startsWith('/login'));
    });

    testWidgets('Enter in the question = «Записати і закрити»', (tester) async {
      final rpc = _rpc();
      final app = await _open(tester, rpc);
      await _makeDirty(app);
      app.router.go('/');
      await tester.pumpAndSettle();
      expect(_dialog(app), isShown);
      await app.screen.keys.enter();
      expect(rpc.count('catalog.save'), 1);
      expect(app.location, '/');
    });

    testWidgets('`go` (Ctrl+K, Alt+digit) on a new item asks too; Esc stays', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await _open(
        tester,
        rpc,
        at: AppRoutes.newCatalogItem('counterparty'),
      );
      await app.catalogItem.field('name').enterText('ТОВ «Гамма»');

      app.router.go('/documents');
      await tester.pumpAndSettle();
      final dialog = _dialog(app);
      expect(dialog, isShown);
      expect(app.screen, showsTextContaining('«Контрагент: новий елемент»'));
      expect(app.location, AppRoutes.newCatalogItem('counterparty'));
      await app.screen.keys.escape(); // = stay
      expect(dialog, isNotShown);
      expect(app.location, AppRoutes.newCatalogItem('counterparty'));
      expect(app.catalogItem.field('name').text, 'ТОВ «Гамма»');
      expect(app.screen, showsText('ТОВ «Гамма»'));
    });

    testWidgets('«Записати і закрити» of a new item: saved, no reopening', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await _open(
        tester,
        rpc,
        at: AppRoutes.newCatalogItem('counterparty'),
      );
      final card = app.catalogItem;
      await card.field('name').enterText('ТОВ «Гамма»');
      await card.field('edrpou').enterText('30000003');
      await card.field('kind').choose('Юридична особа');

      app.router.go('/documents');
      await tester.pumpAndSettle();
      await _dialog(app).saveAndClose();
      expect(rpc.count('catalog.save'), 1);
      expect(app.location, '/documents');
      expect(app.catalogItem, isNotShown);
    });

    testWidgets('a failed save keeps the card open with the error', (
      tester,
    ) async {
      final rpc = _rpc()
        ..onError(
          'catalog.save',
          const RpcException(
            code: RpcErrorCode.businessRule,
            message: 'Контрагент з таким ЄДРПОУ вже є',
          ),
        );
      final app = await _open(tester, rpc);
      await _makeDirty(app);

      app.router.go('/catalogs');
      await tester.pumpAndSettle();
      await _dialog(app).saveAndClose();
      expect(rpc.count('catalog.save'), 1);
      expect(app.location, _card);
      expect(app.screen, showsText(_iban));
      expect(
        app.screen,
        showsTextContaining('Контрагент з таким ЄДРПОУ вже є', times: null),
      );
    });

    testWidgets('the browser history asks too', (tester) async {
      final rpc = _rpc();
      final app = await _open(tester, rpc);
      await _makeDirty(app);
      final message = const JSONMethodCodec().encodeMethodCall(
        const MethodCall('pushRouteInformation', {
          'location': '/documents',
          'state': null,
        }),
      );
      await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
        'flutter/navigation',
        message,
        (_) {},
      );
      await tester.pumpAndSettle();
      final dialog = _dialog(app);
      expect(dialog, isShown);
      await dialog.discard();
      expect(app.location, '/documents');
      expect(rpc.count('catalog.save'), 0);
    });

    testWidgets(
      'an address typed while «Закрити картку?» of Esc is open waits for its answer: the question does not stay over the next page',
      (tester) async {
        final rpc = _rpc();
        final app = await _open(tester, rpc);
        await _makeDirty(app);
        await app.screen.keys.escape();
        final dialog = _dialog(app);
        expect(dialog, isShown);
        await app.typeAddress('/documents');
        expect(app.location, _card);
        expect(app.screen, showsText('Закрити картку?'));
        await dialog.discard();
        expect(app.location, '/documents');
        expect(app.catalogItem, isNotShown);
        expect(app.screen, hidesText('Закрити картку?'));
        expect(rpc.count('catalog.save'), 0);
      },
    );

    testWidgets('a clean card leaves at once', (tester) async {
      final app = await _open(tester, _rpc());
      await app.shell.openSection('inventory');
      expect(_dialog(app), isNotShown);
      expect(app.location, AppRoutes.section('inventory'));
    });
  });

  group('a navigation a card below cancels', () {
    // A card opened from another card (a contract from the counterparty): the
    // side menu or Ctrl+K asks the upper card first, then the card below, and
    // «Продовжити редагування» there cancels the navigation. The upper card has
    // already agreed, but its Ctrl+Enter, «Записати і закрити», «←» and Esc
    // must still work afterwards.
    Future<TestApp> openTwo(WidgetTester tester, FakeRpc rpc) async {
      final app = await _open(tester, rpc);
      await _makeDirty(app);
      unawaited(app.router.push(AppRoutes.catalogItem('counterparty', betaId)));
      await tester.pumpAndSettle();
      await app.catalogItem.field('iban').enterText(_iban);
      expect(app.screen, showsTextContaining('ТОВ «Бета» *'));
      app.router.go('/documents');
      await tester.pumpAndSettle();
      // The upper card: «Записати і закрити».
      await _dialog(app).saveAndClose();
      expect(rpc.count('catalog.save'), 1);
      // The card below: «Продовжити редагування».
      expect(app.screen, showsTextContaining('«Контрагент: ТОВ «Альфа»»'));
      await _dialog(app).stay();
      expect(app.location, AppRoutes.catalogItem('counterparty', betaId));
      expect(app.screen, showsText('Контрагент: ТОВ «Бета»'));
      return app;
    }

    testWidgets('Ctrl+Enter still closes the upper card', (tester) async {
      final rpc = _rpc();
      final app = await openTwo(tester, rpc);
      await app.catalogItem.saveAndClose();
      expect(app.location, _card);
      expect(app.screen, showsTextContaining('ТОВ «Альфа» *'));
    });

    testWidgets('«←» still closes it', (tester) async {
      final app = await openTwo(tester, _rpc());
      await app.catalogItem.closeButton.tap();
      expect(app.location, _card);
    });

    testWidgets('new changes are asked about again', (tester) async {
      final rpc = _rpc();
      final app = await openTwo(tester, rpc);
      await app.catalogItem.field('address').enterText('м. Київ');
      await app.catalogItem.close();
      final dialog = _dialog(app);
      expect(dialog, isShown);
      expect(app.screen, showsTextContaining('«Контрагент: ТОВ «Бета»»'));
      await dialog.discard();
      expect(app.location, _card);
    });
  });

  group('«←», Esc and Ctrl+Enter', () {
    testWidgets('«←»: one question, «Закрити без запису» returns once', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await _open(tester, rpc);
      await _makeDirty(app);

      final close = app.catalogItem.closeButton;
      expect(close.tooltip, 'Назад (Esc)');
      await close.tap();
      final dialog = _dialog(app);
      expect(dialog, isShown);
      await dialog.discard();
      // The route's onExit does not ask a second time.
      expect(dialog, isNotShown);
      expect(app.location, _list);
      expect(rpc.count('catalog.save'), 0);
    });

    testWidgets('Esc, then «Записати і закрити» saves and returns', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await _open(tester, rpc);
      await _makeDirty(app);

      await app.catalogItem.close();
      final dialog = _dialog(app);
      await dialog.saveAndClose();
      expect(rpc.count('catalog.save'), 1);
      expect(dialog, isNotShown);
      expect(app.location, _list);
    });

    testWidgets('Ctrl+Enter saves and closes without a question', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await _open(tester, rpc);
      await _makeDirty(app);
      await app.catalogItem.saveAndClose();
      expect(rpc.count('catalog.save'), 1);
      expect(_dialog(app), isNotShown);
      expect(app.location, _list);
    });
  });
}
