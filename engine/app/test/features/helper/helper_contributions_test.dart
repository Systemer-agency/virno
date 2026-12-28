// What the helper adds to the program: its button on the top bar, its key, and
// «Пояснити помилку» beside a refusal of the server.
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
import 'helper_avatar/helper_avatar_harness.dart';
import 'helper_panel/helper_panel_harness.dart';

final _id = counterparties.first['id']! as String;
final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

void main() {
  testWidgets('the button and Ctrl+Shift+F1 open the panel', (tester) async {
    final server = HelperServer(standardRpc());
    final app = await pumpApp(
      tester,
      server.rpc,
      overrides: server.overrides,
      store: server.store(consent: 'data'),
    );
    final button = app.shell.topBar.button(const Key('top-bar-helper'));
    expect(button.tooltip, 'Помічник (Ctrl+Shift+F1)');
    expect(app.shell.docks.shownDock, isNull);
    await app.screen.keys.activator(helperKey);
    expect(app.shell.docks.shownDock, 'helper');
    expect(app.screen.first(HelperPanelHarness.kind).question.writes, isTrue);
    await button.tap();
    expect(app.shell.docks.shownDock, isNull);
  }, variant: _desktop);

  testWidgets('with the panel closed the button thinks, tells of the answer, '
      'and forgets it when the panel opens', (tester) async {
    final server = HelperServer(standardRpc());
    final app = await pumpApp(
      tester,
      server.rpc,
      overrides: server.overrides,
      store: server.store(consent: 'questions'),
    );
    final button = app.shell.topBar.button(const Key('top-bar-helper'));
    HelperAvatarHarness face() => button.first(HelperAvatarHarness.kind);
    HelperPanelHarness panel() => app.screen.first(HelperPanelHarness.kind);
    expect(face().mood, AvatarMood.calm);

    HarnessSettle.framesOnly();
    await app.screen.keys.activator(helperKey);
    // The answer comes with the panel open: there is nothing to tell.
    server.answers([helperAnswer('Перша.')]);
    await panel().ask('Що це?');
    expect(panel().text, contains('Перша.'));
    expect(face().mood, AvatarMood.calm);

    final later = server.answersLater();
    await panel().ask('А це?');
    expect(face().mood, AvatarMood.thinking);
    await app.screen.keys.activator(helperKey);
    expect(app.shell.docks.shownDock, isNull);
    expect(face().mood, AvatarMood.thinking);
    later.complete(helperAnswer('Друга.'));
    await app.screen.settle();
    expect(face().mood, AvatarMood.pleased);

    await app.screen.keys.activator(helperKey);
    expect(panel().text, contains('Друга.'));
    expect(face().mood, AvatarMood.calm);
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
