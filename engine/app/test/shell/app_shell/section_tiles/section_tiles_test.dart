// «Розділи» of a phone: a page of tiles, each in the colour of its section, with its
// picture and its whole name.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/auth/auth_controller.dart';

import '../../../harness_core/harness.dart';
import '../../../support/app_fonts.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';

void main() {
  setUpAll(loadAppFonts);

  testWidgets(
    'every section is a tile in its own colour, two in a line, no name '
    'cut; the last one alone takes the whole line',
    (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: WindowSize.phone,
        store: {'session.period': '2026-03', 'ui.theme': 'virno'},
      );
      final shell = app.shell;
      await shell.navMenuButton.touch();
      final SectionTilesHarness tiles = shell.navDrawer.first(
        SectionTilesHarness.kind,
      );
      final codes = shell.sections;
      expect(codes.length, greaterThan(9));
      final page = tiles.rect;
      final looks = DsSections.maybeOf(shell.element)!;
      expect(tiles.colorOf('sales'), looks.of(DsSectionKind.sales).band);
      expect(tiles.colorOf('cash'), isNot(tiles.colorOf('sales')));
      for (final (i, code) in codes.indexed) {
        await shell.revealSection(code);
        final tile = tiles.tile(code).rect;
        expect(tile.height, greaterThanOrEqualTo(44), reason: code);
        expect(tiles.pictureOf(code), isShown, reason: code);
        expect(tiles.tile(code).clippedTexts(), isEmpty, reason: code);
        final alone = i == codes.length - 1 && codes.length.isOdd;
        expect(
          tile.width,
          alone ? greaterThan(page.width * 0.8) : lessThan(page.width / 2),
          reason: code,
        );
      }
    },
  );

  testWidgets('a tile opens its section and puts the page of tiles away', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), window: WindowSize.phone);
    await app.shell.navMenuButton.touch();
    await app.shell.section('sales').touch();
    expect(app.location, '/section/sales');
    expect(app.shell.navDrawer, isNotShown);
  });

  testWidgets('«Вийти» is under the tiles', (tester) async {
    final rpc = withAuth(standardRpc(), signedIn: annaId);
    final app = await pumpApp(
      tester,
      rpc,
      window: WindowSize.phone,
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$annaId',
      },
    );
    await app.shell.navMenuButton.touch();
    final tiles = app.shell.navDrawer.first(SectionTilesHarness.kind);
    await tiles.logout.ensureVisible();
    await tiles.logout.touch();
    expect(rpc.count('auth.logout'), 1);
    expect(app.location, startsWith('/login'));
  });

  testWidgets(
    'a menu that could not be loaded says so and «Повторити» loads it',
    (tester) async {
      var fail = true;
      final rpc = standardRpc();
      final sections = rpc.handlerOf('meta.sections')!;
      rpc.on('meta.sections', (p) {
        if (fail) {
          throw const RpcException(
            code: RpcErrorCode.network,
            message: 'Сервер недоступний',
          );
        }
        return sections(p);
      });
      final app = await pumpApp(tester, rpc, window: WindowSize.phone);
      await app.shell.navMenuButton.touch();
      expect(
        app.shell.sectionsError,
        showsText('Не вдалося завантажити розділи'),
      );
      fail = false;
      await app.shell.retrySections();
      expect(app.shell.section('sales'), isShown);
    },
  );
}
