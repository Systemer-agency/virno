// What the helper adds to the program: its button on the page or on the top bar,
// its key, and «Пояснити помилку» beside a refusal of the server.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show Key;
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/helper/helper_avatar/helper_avatar.dart';
import 'package:oblik/features/helper/helper_contributions.dart';
import 'package:oblik/shell/routes.dart';

import '../../harness_core/harness.dart';
import '../../shell/place_actions/place_actions_harness.dart';
import '../../support/fixtures.dart';
import '../../support/fixtures_helper.dart';
import '../../support/test_app.dart';
import 'helper_corner/helper_corner_harness.dart';
import 'helper_panel/helper_panel_harness.dart';

final _id = counterparties.first['id']! as String;
final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

void main() {
  testWidgets(
    'the button on the page and Ctrl+Shift+F1 open the panel; the bar '
    'has a button only while that one is hidden',
    (tester) async {
      final server = HelperServer(standardRpc());
      final app = await pumpApp(
        tester,
        server.rpc,
        overrides: server.overrides,
        store: server.store(consent: 'data'),
      );
      final corner = app.screen.first(HelperCornerHarness.kind);
      final onBar = app.shell.topBar.button(const Key('top-bar-helper'));
      expect(app.shell.docks.shownDock, isNull);
      expect(onBar, isNotShown);
      await app.screen.keys.activator(helperKey);
      expect(app.shell.docks.shownDock, 'helper');
      expect(app.screen.first(HelperPanelHarness.kind).question.writes, isTrue);
      await app.screen.keys.activator(helperKey);
      expect(app.shell.docks.shownDock, isNull);

      await corner.chooseInMenu('helper_corner_hide');
      expect(corner.isThere, isFalse);
      expect(onBar.tooltip, 'Помічник (Ctrl+Shift+F1)');
      await onBar.tap();
      expect(app.shell.docks.shownDock, 'helper');
      await onBar.tap();
      expect(app.shell.docks.shownDock, isNull);
    },
    variant: _desktop,
  );

  testWidgets('with the panel closed the button thinks, tells of the answer, '
      'and forgets it when the panel opens', (tester) async {
    final server = HelperServer(standardRpc());
    final app = await pumpApp(
      tester,
      server.rpc,
      overrides: server.overrides,
      store: server.store(consent: 'questions'),
    );
    final corner = app.screen.first(HelperCornerHarness.kind);
    HelperPanelHarness panel() => app.screen.first(HelperPanelHarness.kind);
    Future<void> toggle() => app.screen.keys.activator(helperKey);
    expect(corner.mood, AvatarMood.calm);

    HarnessSettle.framesOnly();
    await toggle();
    // The answer comes with the panel open: there is nothing to tell.
    server.answers([helperAnswer('Перша.')]);
    await panel().ask('Що це?');
    expect(panel().text, contains('Перша.'));
    await toggle();
    expect(corner.mood, AvatarMood.calm);

    await toggle();
    final later = server.answersLater();
    await panel().ask('А це?');
    await toggle();
    expect(app.shell.docks.shownDock, isNull);
    expect(corner.mood, AvatarMood.thinking);
    expect(corner.character.texts, contains('Думаю'));
    later.complete(helperAnswer('Друга.'));
    await app.screen.settle();
    expect(corner.mood, AvatarMood.pleased);
    expect(corner.character.texts, contains('Є відповідь'));

    await toggle();
    expect(panel().text, contains('Друга.'));
    await toggle();
    expect(corner.mood, AvatarMood.calm);
  }, variant: _desktop);

  testWidgets('«Пояснити помилку» beside a refused save asks about the refusal '
      'as the person saw it', (tester) async {
    final server = HelperServer(standardRpc());
    server.rpc
      ..on('catalog.get', (_) => counterparties.first)
      ..onError(
        'catalog.save',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Перевірте заповнення полів',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'data.edrpou', 'message': 'Код ЄДРПОУ має 8 цифр'},
            ],
          },
        ),
      );
    server.answers([helperAnswer('Код має вісім цифр.')]);
    final app = await pumpApp(
      tester,
      server.rpc,
      location: AppRoutes.catalogItem('counterparty', _id),
      overrides: server.overrides,
      store: server.store(consent: 'questions'),
    );
    final card = app.catalogItem;
    await card.field('edrpou').enterText('123');
    await card.save();
    expect(
      card
          .first(FormErrorNoteHarness.kind)
          .first(PlaceActionsHarness.kind)
          .labels,
      ['Пояснити помилку (Ctrl+Shift+F8)'],
    );
    await card.keys.ctrlShift(LogicalKeyboardKey.f8);
    expect(app.shell.docks.shownDock, 'helper');
    expect(
      server.sent.single['text'],
      allOf(contains('Перевірте заповнення'), contains('має 8 цифр')),
    );
    expect(
      app.screen.first(HelperPanelHarness.kind).text,
      contains('Код має вісім цифр.'),
    );
  }, variant: _desktop);
}
