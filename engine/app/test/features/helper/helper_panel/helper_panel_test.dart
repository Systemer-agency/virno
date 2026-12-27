// The panel of the helper: the consent before the first question, a question
// and its answer with links to the screens, the face of the avatar for each
// state, and the way back from a failure.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show Key;
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/helper/helper_avatar/helper_avatar.dart';
import 'package:oblik/features/helper/helper_contributions.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_helper.dart';
import '../../../support/test_app.dart';
import 'helper_panel_harness.dart';

final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

void main() {
  late HelperServer server;

  Future<(TestApp, HelperPanelHarness)> open(
    WidgetTester tester, {
    String? consent = 'data',
    bool model = true,
    Size window = const Size(1600, 1000),
  }) async {
    server = HelperServer(standardRpc(), model: model);
    final app = await pumpApp(
      tester,
      server.rpc,
      overrides: server.overrides,
      store: server.store(consent: consent),
      window: window,
    );
    await app.shell.topBar.button(const Key('top-bar-helper')).tap();
    return (app, app.screen.first(HelperPanelHarness.kind));
  }

  testWidgets('the first time it says where the questions go and asks; the '
      'data of the base is a choice of its own, off at first', (tester) async {
    final (_, panel) = await open(tester, consent: null);
    expect(panel.text, contains(helperModel));
    expect(panel.text, contains(helperProvider));
    expect(panel.question, isNotShown);
    expect(panel.consentData.isChecked, isFalse);
    expect(server.rpc.count('helper.reply'), 0);

    await panel.beginButton.tap();
    expect(panel.question.writes, isTrue);
    expect(panel.words, 'Чим допомогти?');
    expect(panel.dataSwitch.isChecked, isFalse);
    expect(panel.suggestions, isNot(contains('Хто нам винен?')));

    // The consent to the data is given and taken back at the bottom.
    await panel.dataSwitch.toggle();
    expect(panel.dataSwitch.isChecked, isTrue);
    expect(panel.suggestions, contains('Хто нам винен?'));
  }, variant: _desktop);

  testWidgets('a question and its answer: a link opens the screen, the copy is '
      'plain text', (tester) async {
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied.add((call.arguments as Map)['text'] as String);
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    final (app, panel) = await open(tester);
    expect(panel.sendButton.isEnabled, isFalse);
    server.answers([
      helperAnswer(
        'Відкрийте [довідку](virno:help-page?page=cash), а не '
        '[сайт](https://example.com).',
      ),
    ]);
    await panel.ask('Де про касу?');
    expect(panel.text, contains('Де про касу?'));
    expect(panel.words, 'Відповідь готова');
    expect(panel.mood, AvatarMood.pleased);
    expect(panel.question.text, isEmpty);
    expect(panel.sendButton.isEnabled, isFalse);
    expect(panel.links, ['довідку']);
    // The next question may be sent as the first one.
    await panel.question.write('А про банк?');
    expect(panel.sendButton.isEnabled, isTrue);

    await panel.copyButton.tap();
    expect(copied.single, contains('Відкрийте довідку'));

    await panel.tapLink('довідку');
    expect(app.location, startsWith('/help/cash'));
    // The panel stays beside the screen it opened.
    expect(app.shell.docks.shownDock, 'helper');
  }, variant: _desktop);

  testWidgets('it looks down while the person writes, reads while it thinks, '
      'and an answer can be stopped', (tester) async {
    final (_, panel) = await open(tester);
    expect(panel.mood, AvatarMood.calm);
    await panel.question.write('Що це?');
    expect(panel.mood, AvatarMood.listening);
    expect(panel.sendButton.isEnabled, isTrue);

    HarnessSettle.framesOnly();
    server.answersLater();
    await panel.question.enter();
    await panel.settle();
    expect(panel.mood, AvatarMood.thinking);
    expect(panel.words, 'Думаю над відповіддю');
    expect(panel.sendButton, isNotShown);
    await panel.stopButton.tap();
    expect(panel.mood, AvatarMood.concerned);
    expect(panel.failure.message, 'Відповідь зупинено');
  }, variant: _desktop);

  testWidgets('a failure offers to repeat; «Нова розмова» clears', (
    tester,
  ) async {
    final (_, panel) = await open(tester);
    server.answers([
      const RpcException(
        code: RpcErrorCode.businessRule,
        message: 'Немає зв\'язку з помічником',
      ),
      helperAnswer('Є відповідь.'),
    ]);
    await panel.ask('Що це?');
    expect(panel.failure.message, contains('Немає зв\'язку'));
    expect(panel.words, 'Відповіді немає');
    await panel.retryButton.tap();
    expect(panel.failure, isNotShown);
    expect(panel.text, contains('Є відповідь.'));

    await panel.clearButton.tap();
    expect(panel.text, isNot(contains('Є відповідь.')));
    expect(panel.suggestions, isNotEmpty);
    expect(panel.clearButton, isNotShown);
  }, variant: _desktop);

  testWidgets('one press asks a question that is offered', (tester) async {
    final (_, panel) = await open(tester);
    server.answers([helperAnswer('ТОВ «Зразок».')]);
    await panel.tapSuggestion('Хто нам винен?');
    expect(server.sent.single['text'], 'Хто нам винен?');
    expect(panel.text, contains('ТОВ «Зразок».'));
    expect(panel.suggestions, isEmpty);
  }, variant: _desktop);

  testWidgets('without a model it says that it only searches the help', (
    tester,
  ) async {
    final (_, panel) = await open(tester, consent: null, model: false);
    expect(panel.question, isShown);
    expect(panel.dataSwitch, isNotShown);
    expect(panel.text, contains('шукає в довідці'));
  }, variant: _desktop);

  testWidgets('on a phone the panel fits the window', (tester) async {
    final (app, panel) = await open(tester, window: const Size(360, 640));
    server.answers([helperAnswer('Відповідь. ' * 80)]);
    await panel.ask('Розкажи про закриття місяця' * 5);
    expect(app.shell.docks.isOverlay, isTrue);
    expect(panel.size.width, lessThanOrEqualTo(360));
    expect(panel.question, isShown);
    expect(helperDock.label, 'Помічник');
  }, variant: _desktop);
}
