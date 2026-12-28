// The helper at the edge of the page: how much of the page it takes, what it
// says first and when, and how the person keeps it.
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/config/server_config.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/features/helper/helper_avatar/helper_avatar.dart';
import 'package:oblik/features/helper/helper_contributions.dart';
import 'package:oblik/features/helper/helper_corner/helper_corner.dart';
import 'package:oblik/features/helper/helper_hints.dart';
import 'package:oblik/features/support_desk/desk_panel.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/fixtures_helper.dart';
import '../../../support/fixtures_workspace.dart';
import '../../../support/test_app.dart';
import '../../support_desk/fake_desk.dart';
import '../helper_panel/helper_panel_harness.dart';
import 'helper_corner_harness.dart';

final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);
const _habitsKey = 'helper.habits.$olegId@${ServerConfig.defaultUrl}';

/// A person who has met the helper.
final _met = {
  'muted': [helloTip.key],
};

/// The declaration is late, and there is an ordinary task.
void _late(HelperServer server) => fakeSignals(server.rpc, {
  'vat': signalView(
    'vat.declaration',
    1,
    task: 'Подати декларацію з ПДВ',
    text: 'Строк минув 20.03.2026.',
    severity: 'ERROR',
    overdue: 1,
    target: {'kind': 'REGFORM', 'form': 'vat_declaration'},
  ),
  'docs': signalView(
    'docs.unposted',
    3,
    task: 'Провести документи',
    target: {'kind': 'DOCUMENT_JOURNAL'},
  ),
});

void main() {
  late HelperServer server;

  Future<(TestApp, HelperCornerHarness)> open(
    WidgetTester tester, {
    String location = '/documents',
    JsonMap? habits,
    String? consent = 'data',
    bool model = true,
    Size window = const Size(1600, 1000),
    void Function(HelperServer)? prepare,
    DeskPanel? desk,
  }) async {
    server = HelperServer(standardRpc(), model: model);
    prepare?.call(server);
    final app = await pumpApp(
      tester,
      server.rpc,
      location: location,
      overrides: [
        ...server.overrides,
        if (desk != null) deskPanelProvider.overrideWithValue(desk),
      ],
      store: {
        ...server.store(consent: consent),
        _habitsKey: jsonEncode(habits ?? _met),
      },
      window: window,
    );
    return (app, app.screen.first(HelperCornerHarness.kind));
  }

  JsonMap saved(TestApp app) =>
      asJsonMap(jsonDecode(app.store.getString(_habitsKey)!));

  testWidgets('it looks out from behind the edge, comes out under the mouse, '
      'and a press opens the panel, where it goes itself', (tester) async {
    final (app, corner) = await open(tester);
    expect(corner.seen, HelperCorner.seen);
    expect(corner.mood, AvatarMood.calm);
    expect(corner.hint, isNull);
    await corner.character.hover();
    expect(corner.seen, greaterThan(HelperAvatar.small));

    await corner.character.click();
    expect(app.shell.docks.shownDock, 'helper');
    expect(corner.isThere, isFalse);
    await app.screen.keys.activator(helperKey);
    expect(app.shell.docks.shownDock, isNull);
    expect(corner.isThere, isTrue);
  }, variant: _desktop);

  testWidgets('it is dragged up, and stays there the next time', (
    tester,
  ) async {
    final (app, corner) = await open(tester);
    final before = corner.height;
    await corner.dragCharacter(-300);
    expect(corner.height, closeTo(before - 300, 1));
    expect(app.shell.docks.shownDock, isNull);
    final place = saved(app)['place']! as num;
    expect(place, inExclusiveRange(0, 0.8));

    // Past the top of the page there is nowhere to go.
    await corner.dragCharacter(-2000);
    expect(corner.height, greaterThan(HelperAvatar.small / 2));
    expect(saved(app)['place'], 0);
  }, variant: _desktop);

  testWidgets('a button of the page under it stays the page\'s: it steps '
      'aside, and comes back when the button is gone', (tester) async {
    final (app, corner) = await open(
      tester,
      location: '/documents/$invoiceId',
      prepare: (s) => s.rpc.onValue('doc.get', invoiceJson()),
    );
    final toggle = app.documentForm.panels.toggleButton;
    await corner.dragCharacter(
      toggle.rect.center.dy - corner.character.center.dy,
    );
    final place = saved(app)['place']! as num;
    expect(corner.character.rect.overlaps(toggle.rect), isFalse);
    expect(
      (corner.character.center.dy - toggle.rect.center.dy).abs(),
      lessThan(HelperAvatar.small * 1.5),
    );

    // The button works, and goes down to the edge of the page with the panel.
    final was = toggle.rect.center.dy;
    await toggle.tap();
    expect(toggle.rect.center.dy, greaterThan(was + 50));
    expect(corner.character.rect.overlaps(toggle.rect), isFalse);
    expect(corner.character.center.dy, closeTo(was, 1));
    expect(saved(app)['place'], place);

    // Dragged from beside a button, it starts from where it is seen.
    await toggle.tap();
    final aside = corner.character.center.dy;
    expect(aside, isNot(closeTo(was, 1)));
    await corner.dragCharacter(-200);
    expect(corner.character.center.dy, closeTo(aside - 200, 1));
  }, variant: _desktop);

  testWidgets('its menu hides it, and the panel brings it back', (
    tester,
  ) async {
    final (app, corner) = await open(tester);
    await corner.chooseInMenu('helper_corner_hide');
    expect(corner.isThere, isFalse);
    expect(saved(app)['hidden'], isTrue);
    expect(
      app.screen.first(SnackHarness.kind).message,
      contains('лишився на верхній панелі'),
    );

    await app.screen.keys.activator(helperKey);
    await app.screen
        .first(HelperPanelHarness.kind)
        .chooseHabit('helper_habit_edge');
    await app.screen.keys.activator(helperKey);
    expect(corner.isThere, isTrue);
  }, variant: _desktop);

  testWidgets('on a phone the page has all the room', (tester) async {
    server = HelperServer(standardRpc());
    final app = await pumpApp(
      tester,
      server.rpc,
      overrides: server.overrides,
      store: server.store(consent: 'data'),
      window: const Size(360, 640),
    );
    expect(app.screen.has(HelperCornerHarness.kind), isFalse);
  }, variant: _desktop);

  testWidgets('the first time it says who it is, once', (tester) async {
    final (app, corner) = await open(tester, habits: {}, consent: null);
    await tester.pump(HelperCorner.pause);
    expect(corner.hint, isNull);
    await corner.waitForPause();
    expect(corner.hint, helloTip.text);
    expect(corner.seen, greaterThan(HelperCorner.speaking));
    // It stands beside the character, whole on the page.
    expect(corner.bubble.right, lessThan(corner.character.rect.left));
    expect(saved(app)['muted'], [helloTip.key]);

    await corner.actButton.tap();
    expect(app.shell.docks.shownDock, 'helper');
    await app.screen.keys.activator(helperKey);
    expect(corner.hint, isNull);
  }, variant: _desktop);

  testWidgets('who has opened the panel knows it already', (tester) async {
    final (app, corner) = await open(tester, habits: {}, consent: null);
    await app.screen.keys.activator(helperKey);
    await app.screen.keys.activator(helperKey);
    expect(corner.isThere, isTrue);
    await corner.waitForPause();
    expect(corner.hint, isNull);
  }, variant: _desktop);

  testWidgets('it speaks of the most urgent task when the person pauses; '
      '«Нагадати завтра» leaves it for another day', (tester) async {
    final (app, corner) = await open(tester, prepare: _late);
    await corner.waitForPause();
    expect(corner.hint, 'Прострочено: подати декларацію з ПДВ');
    expect(corner.detail, 'Строк минув 20.03.2026.');
    // Nothing of it goes to the model.
    expect(server.rpc.count('helper.reply'), 0);

    await corner.laterButton.tap();
    expect(corner.hint, isNull);
    expect(saved(app)['shown'], {'task.vat.declaration': '2026-03-20'});
    // Neither in half an hour nor after it: it was said today.
    await tester.pump(HelperCorner.rest);
    await corner.character.hover();
    await corner.waitForPause();
    expect(corner.hint, isNull);
  }, variant: _desktop);

  testWidgets('under the support desk it says nothing: the typing there is not '
      'a pause', (tester) async {
    final desk = FakeDeskPanel()..shown = true;
    final (app, corner) = await open(tester, prepare: _late, desk: desk);
    await corner.waitForPause();
    expect(corner.hint, isNull);
    // Nothing was spent: it is said once the desk is gone.
    expect(saved(app)['shown'], isNull);
    desk.shown = false;
    await corner.character.hover();
    await corner.waitForPause();
    expect(corner.hint, 'Прострочено: подати декларацію з ПДВ');
  }, variant: _desktop);

  testWidgets('the button of a task opens the place where it is done', (
    tester,
  ) async {
    final (app, corner) = await open(tester, prepare: _late);
    await corner.waitForPause();
    await corner.actButton.tap();
    expect(app.location, startsWith('/regforms'));
    expect(corner.hint, isNull);
  }, variant: _desktop);

  testWidgets('«Не нагадувати про це» is for ever', (tester) async {
    final (app, corner) = await open(tester, prepare: _late);
    await corner.waitForPause();
    await corner.muteButton.tap();
    expect(corner.hint, isNull);
    expect(saved(app)['muted'], contains('task.vat.declaration'));
  }, variant: _desktop);

  testWidgets('it is silent on the dashboard, which shows the tasks', (
    tester,
  ) async {
    final (_, corner) = await open(tester, location: '/', prepare: _late);
    await corner.waitForPause();
    expect(corner.hint, isNull);
  }, variant: _desktop);

  testWidgets('it is silent when told to be', (tester) async {
    final (_, corner) = await open(
      tester,
      habits: {..._met, 'silent': true},
      prepare: _late,
    );
    await corner.waitForPause();
    expect(corner.hint, isNull);
    expect(server.rpc.count('review.signal.list'), 0);
  }, variant: _desktop);

  testWidgets('it is silent while the person works, and speaks at the first '
      'pause', (tester) async {
    final (app, corner) = await open(tester, prepare: _late);
    for (var i = 0; i < 4; i++) {
      await app.screen.keys.press(LogicalKeyboardKey.shiftLeft);
      await tester.pump(HelperCorner.pause);
    }
    expect(corner.hint, isNull);
    expect(server.rpc.count('review.signal.list'), 0);
    await corner.waitForPause();
    expect(corner.hint, isNotNull);
  }, variant: _desktop);

  testWidgets('what it says goes away once it could be read', (tester) async {
    final (app, corner) = await open(tester, prepare: _late);
    await corner.waitForPause();
    expect(corner.hint, isNotNull);
    // The person is away: it waits.
    await tester.pump(HelperCorner.stay);
    await app.screen.settle();
    expect(corner.hint, isNotNull);
    await app.screen.keys.press(LogicalKeyboardKey.shiftLeft);
    await tester.pump(HelperCorner.stay);
    await app.screen.settle();
    expect(corner.hint, isNull);
  }, variant: _desktop);

  testWidgets('Esc puts away what it says', (tester) async {
    final (_, corner) = await open(tester, prepare: _late);
    await corner.waitForPause();
    await corner.laterButton.focus();
    await corner.keys.press(LogicalKeyboardKey.escape);
    expect(corner.hint, isNull);
  }, variant: _desktop);

  testWidgets('on an unposted document it offers to fill it in, once: the '
      'beginning of the question is in the field', (tester) async {
    final (app, corner) = await open(
      tester,
      location: '/documents/$invoiceId',
      prepare: (s) => s.rpc.onValue('doc.get', invoiceJson(status: 'DRAFT')),
    );
    await corner.waitForPause();
    expect(corner.hint, fillTip.text);
    await corner.actButton.tap();
    final panel = app.screen.first(HelperPanelHarness.kind);
    expect(panel.question.text, 'Заповніть цей документ: ');
    expect(panel.question.writes, isTrue);
    expect(server.rpc.count('helper.reply'), 0);
    expect(saved(app)['muted'], contains(fillTip.key));
  }, variant: _desktop);

  testWidgets('without the data of the base it does not promise to fill in', (
    tester,
  ) async {
    final (_, corner) = await open(
      tester,
      location: '/documents/$invoiceId',
      consent: 'questions',
      prepare: (s) => s.rpc.onValue('doc.get', invoiceJson(status: 'DRAFT')),
    );
    await corner.waitForPause();
    expect(corner.hint, isNull);
  }, variant: _desktop);

  testWidgets('an answer that came with the panel closed is told at once and '
      'waits until it is read', (tester) async {
    final (app, corner) = await open(tester);
    HarnessSettle.framesOnly();
    await app.screen.keys.activator(helperKey);
    final later = server.answersLater();
    await app.screen.first(HelperPanelHarness.kind).ask('Що це?');
    await app.screen.keys.activator(helperKey);
    expect(corner.mood, AvatarMood.thinking);
    expect(corner.seen, greaterThan(HelperAvatar.small));

    later.complete(helperAnswer('Ось що.'));
    await app.screen.settle();
    expect(corner.hint, 'Відповідь готова');
    expect(corner.mood, AvatarMood.pleased);
    await corner.character.hover();
    await tester.pump(HelperCorner.stay * 3);
    expect(corner.hint, 'Відповідь готова');

    await corner.actButton.tap();
    expect(app.screen.first(HelperPanelHarness.kind).text, contains('Ось що.'));
    await app.screen.keys.activator(helperKey);
    expect(corner.hint, isNull);
  }, variant: _desktop);
}
