// The panel of the helper: the consent before the first question, a question
// and its answer with links to the screens, the face of the avatar for each
// state, and the way back from a failure.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show Key;
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/helper/helper_avatar/helper_avatar.dart';
import 'package:oblik/features/helper/helper_contributions.dart';
import 'package:oblik/shell/screen_context.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_helper.dart';
import '../../../support/fixtures_workspace.dart';
import '../../../support/test_app.dart';
import 'helper_panel_harness.dart';

/// What the model fills in: one row of goods for the first counterparty.
final _invoice = <String, Object?>{
  'type': 'trade.sales_invoice',
  'header': {'counterparty': counterparties.first['id']},
  'tables': {
    'goods': [
      {'item': items.first['id'], 'qty': '2', 'price': '100.00'},
    ],
  },
};

/// `catalog.get` of the counterparties and the items.
Object? named(JsonMap p) =>
    [...counterparties, ...items].firstWhere((i) => i['id'] == p['id']);

/// The rows of goods in the form on the screen.
int screenRows(TestApp app) {
  final body = app.container.read(screenContextProvider).read().object!.body!;
  return asJsonList(asJsonMap(body['tables'])['goods']).length;
}

/// Four tasks, the first of them late.
void _tasks(HelperServer s) => fakeSignals(s.rpc, {
  for (final (i, task) in [
    'Подати декларацію з ПДВ',
    'Закрити місяць',
    'Провести документи',
    'Звірити банк',
  ].indexed)
    task: signalView(
      'signal$i',
      i + 1,
      task: task,
      severity: i == 0 ? 'ERROR' : 'WARNING',
      overdue: i == 0 ? 1 : null,
      target: {'kind': 'REGFORM', 'form': 'vat_declaration'},
    ),
});

final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

void main() {
  late HelperServer server;

  Future<(TestApp, HelperPanelHarness)> open(
    WidgetTester tester, {
    String? consent = 'data',
    bool model = true,
    Size window = const Size(1600, 1000),
    String location = '/',
    void Function(HelperServer)? prepare,
  }) async {
    server = HelperServer(standardRpc(), model: model);
    prepare?.call(server);
    final app = await pumpApp(
      tester,
      server.rpc,
      location: location,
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
    expect(panel.words, endsWith('Чим допомогти?'));
    expect(panel.dataSwitch.isChecked, isFalse);
    expect(panel.functions, isNot(contains('Хто нам винен')));

    // The consent to the data is given and taken back at the bottom.
    await panel.dataSwitch.toggle();
    expect(panel.dataSwitch.isChecked, isTrue);
    expect(panel.functions, contains('Хто нам винен'));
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
    expect(panel.functions, isNotEmpty);
    expect(panel.clearButton, isNotShown);
  }, variant: _desktop);

  testWidgets('a ready function asks its question; what may come next is a '
      'button under the answer', (tester) async {
    final (_, panel) = await open(tester);
    server.answers([
      helperAnswer('ТОВ «Зразок».\n\n[Що з цього прострочено?](virno:ask)'),
      helperAnswer('Нічого.'),
    ]);
    await panel.run('Хто нам винен');
    expect(server.sent.single['text'], startsWith('Хто нам винен?'));
    expect(panel.text, contains('ТОВ «Зразок».'));
    expect(panel.functions, isEmpty);
    expect(panel.next, ['Що з цього прострочено?']);

    await panel.tapNext('Що з цього прострочено?');
    expect(server.sent.last['text'], 'Що з цього прострочено?');
    expect(panel.next, isEmpty);
  }, variant: _desktop);

  testWidgets('a function that needs a description puts its beginning into the '
      'field, before what is typed', (tester) async {
    final (_, panel) = await open(tester);
    await panel.question.write('оплата від ТОВ «Зразок»');
    await panel.run('Створити документ за описом');
    expect(panel.question.text, 'Створіть документ: оплата від ТОВ «Зразок»');
    expect(panel.question.writes, isTrue);
    expect(server.rpc.count('helper.reply'), 0);
  }, variant: _desktop);

  testWidgets('it begins with the most urgent tasks, each opens its place', (
    tester,
  ) async {
    final (app, panel) = await open(
      tester,
      location: '/documents',
      prepare: _tasks,
    );
    expect(panel.text, contains('Що зробити: найперше з 4'));
    expect(panel.tasks, [
      ['Подати декларацію з ПДВ', 'Прострочено'],
      ['Закрити місяць (2)', 'Увага'],
      ['Провести документи (3)', 'Увага'],
    ]);
    await panel.openTask(0);
    expect(app.location, startsWith('/regforms'));
  }, variant: _desktop);

  testWidgets('the dashboard shows the tasks itself', (tester) async {
    final (_, panel) = await open(tester, prepare: _tasks);
    expect(panel.tasks, isEmpty);
    expect(panel.functions, isNotEmpty);
  }, variant: _desktop);

  testWidgets('a document from a description: the card says what is in it, the '
      'button opens an unsaved form', (tester) async {
    final (app, panel) = await open(
      tester,
      prepare: (s) => s.rpc
        ..on('doc.new', (_) => invoiceJson(id: null))
        ..on('catalog.get', named),
    );
    server.answers([
      helperCalls([('draft', _invoice)]),
      helperAnswer('Перевірте ціну.'),
    ]);
    await panel.ask('Створіть накладну');
    expect(panel.drafts, 1);
    final card = panel.draft(1).join(' ');
    expect(card, contains('Реалізація товарів і послуг'));
    expect(card, contains('ще ніде не записана'));
    expect(card, contains(counterparties.first['name']));
    expect(server.rpc.count('doc.save'), 0);

    await panel.draftButton(1).tap();
    expect(app.location, startsWith('/documents/new'));
    expect(app.documentForm.isDirty, isTrue);
    expect(server.rpc.count('doc.save'), 0);
  }, variant: _desktop);

  testWidgets('the open document is filled in by the button, once', (
    tester,
  ) async {
    final (app, panel) = await open(
      tester,
      location: '/documents/$invoiceId',
      prepare: (s) => s.rpc
        ..onValue('doc.get', invoiceJson(status: 'DRAFT'))
        ..on('catalog.get', named),
    );
    final before = screenRows(app);
    server.answers([
      helperCalls([
        ('draft', {..._invoice, 'open': true}..remove('header')),
      ]),
      helperAnswer('Рядок додасться до наявних.'),
    ]);
    await panel.ask('Додайте ще рядок');
    expect(screenRows(app), before);
    await panel.draftButton(1).tap();
    expect(screenRows(app), before + 1);
    expect(panel.draftButton(1).isEnabled, isFalse);
    expect(panel.draftButton(1).label, 'Вписано у форму');
    expect(panel.draft(1), contains('У формі на екрані: ще не записано'));
    expect(server.rpc.count('doc.save'), 0);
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
