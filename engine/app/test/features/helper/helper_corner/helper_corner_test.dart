// The button of the helper in the corner of the page: its place, what the helper
// says first and when, and how the person keeps it.
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show Key;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/config/server_config.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart' show DsSpace;
import 'package:oblik/features/helper/helper_avatar/helper_avatar.dart';
import 'package:oblik/features/helper/helper_contributions.dart';
import 'package:oblik/features/helper/helper_corner/helper_corner.dart';
import 'package:oblik/features/helper/helper_hints.dart';
import 'package:oblik/features/support_desk/desk_panel.dart';

import '../../../core/ui/ds/page/keep_clear_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/fixtures_helper.dart';
import '../../../support/fixtures_workspace.dart';
import '../../../support/test_app.dart';
import '../../dashboard/dashboard_page/dashboard_page_harness.dart';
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

  testWidgets('it is in the corner with its name, and a press opens the window '
      'in its place', (tester) async {
    final (app, corner) = await open(tester);
    expect(corner.rect.right - corner.character.rect.right, DsSpace.xxl);
    expect(corner.rect.bottom - corner.character.rect.bottom, DsSpace.xxl);
    expect(corner.character.size.height, HelperCorner.height);
    expect(corner.character.texts, ['Помічник', 'Є запитання?']);
    expect(corner.mood, AvatarMood.calm);
    expect(corner.hint, isNull);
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
    expect(place, inExclusiveRange(0, 1));

    // Past the top of the page there is nowhere to go.
    await corner.dragCharacter(-2000);
    expect(corner.height, greaterThan(HelperCorner.height / 2));
    expect(saved(app)['place'], 0);
  }, variant: _desktop);

  testWidgets('a button of the page under it stays the page\'s: it steps '
      'aside, and comes back when the button is gone', (tester) async {
    final (app, corner) = await open(tester);
    final create = app.journal.createButton.rect;
    // Still over the button. Its middle may be above the highest place of the
    // character, as the button stands in the row of the title.
    final put = create.bottom;
    await corner.dragCharacter(put - corner.character.center.dy);
    final place = saved(app)['place']! as num;
    final aside = corner.character.center.dy;
    expect(corner.character.rect.overlaps(create), isFalse);
    expect(
      (aside - create.center.dy).abs(),
      inExclusiveRange(1, HelperCorner.height * 3),
    );

    // Another page has no button there: it comes to where it was put.
    app.router.go('/help');
    await corner.settle();
    expect(corner.character.center.dy, closeTo(put, 1));
    expect(saved(app)['place'], place);

    // Dragged from beside a button, it starts from where it is seen.
    app.router.go('/documents');
    await corner.settle();
    expect(corner.character.center.dy, closeTo(aside, 1));
    await corner.dragCharacter(200);
    expect(corner.character.center.dy, closeTo(aside + 200, 1));
  }, variant: _desktop);

  for (final window in const [Size(1280, 700), Size(1366, 768)]) {
    testWidgets('in a low window (${window.width.toInt()}×'
        '${window.height.toInt()}) it is the face alone, and no part of the '
        'totals of a document is under it', (tester) async {
      final (app, corner) = await open(
        tester,
        location: '/documents/$invoiceId',
        window: window,
        prepare: (s) => s.rpc.onValue('doc.get', invoiceJson(status: 'DRAFT')),
      );
      final totals = app.documentForm.first(KeepClearHarness.kind).rect;
      expect(corner.character.size, const Size.square(HelperCorner.lowHeight));
      expect(corner.character.texts, isEmpty);
      expect(corner.character.rect.overlaps(totals), isFalse);
      // Put on the edge of the figures, where it would hide a small part of a
      // wide box, it steps aside too.
      await corner.dragCharacter(totals.center.dy - corner.character.center.dy);
      expect(corner.character.rect.overlaps(totals), isFalse);
    }, variant: _desktop);
  }

  testWidgets(
    'no part of the totals of a report is under it: they do not scroll '
    'from under it',
    (tester) async {
      final (app, corner) = await open(
        tester,
        location: '/reports/trial_balance?run=1',
        prepare: (s) => s.rpc.onValue('report.run', trialBalanceResult),
      );
      final totals = app.report.table.totals.rect;
      expect(totals.width, greaterThan(corner.character.rect.width));
      expect(corner.character.rect.overlaps(totals), isFalse);
      expect(corner.character.rect.bottom, lessThanOrEqualTo(totals.top));
    },
    variant: _desktop,
  );

  testWidgets('no sum of the desk is under it, wherever it was put', (
    tester,
  ) async {
    final (app, corner) = await open(
      tester,
      location: '/',
      window: const Size(1440, 900),
    );
    final sums = app
        .harness(DashboardPageHarness.kind)
        .payablesTile
        .all(KeepClearHarness.kind);
    expect(sums, isNotEmpty);
    for (final sum in sums) {
      await corner.dragCharacter(
        sum.rect.center.dy - corner.character.center.dy,
      );
      expect(corner.character.rect.overlaps(sum.rect), isFalse);
    }
  }, variant: _desktop);

  testWidgets('a phone held sideways has no room for it: its button is on the '
      'bar', (tester) async {
    final (app, corner) = await open(tester, window: const Size(844, 390));
    expect(corner.isThere, isFalse);
    await app.screen.button(const Key('top-bar-helper')).tap();
    expect(app.shell.docks.shownDock, 'helper');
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

  testWidgets('on a phone it is the face alone, and the window is a sheet', (
    tester,
  ) async {
    final (app, corner) = await open(tester, window: const Size(360, 640));
    expect(corner.character.size, const Size.square(HelperCorner.height));
    await corner.character.tap();
    expect(app.shell.docks.shownDock, 'helper');
    expect(app.shell.docks.isOverlay, isTrue);
    expect(corner.isThere, isFalse);
  }, variant: _desktop);

  testWidgets('the first time it says who it is, once', (tester) async {
    final (app, corner) = await open(tester, habits: {}, consent: null);
    await tester.pump(HelperCorner.pause);
    expect(corner.hint, isNull);
    await corner.waitForPause();
    expect(corner.hint, helloTip.text);
    expect(corner.mood, AvatarMood.idea);
    expect(corner.bubble.bottom, lessThan(corner.character.rect.top));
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
      '«Пізніше» leaves it for another day', (tester) async {
    final (app, corner) = await open(tester, prepare: _late);
    await corner.waitForPause();
    expect(corner.hint, 'Прострочено: подати декларацію з ПДВ');
    expect(corner.detail, 'Строк минув 20.03.2026.');
    // Nothing of it goes to the model.
    expect(server.rpc.count('helper.reply'), 0);

    await corner.laterButton.tap();
    expect(corner.hint, isNull);
    expect(saved(app)['shown'], {'task.vat.declaration': '2026-03-20'});
    // It was said today.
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

  testWidgets('«Не нагадувати про таке» is for ever', (tester) async {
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

  testWidgets('it is silent when told to be, also by an earlier version', (
    tester,
  ) async {
    final (app, corner) = await open(
      tester,
      habits: {..._met, 'silent': true},
      prepare: _late,
    );
    await corner.waitForPause();
    expect(corner.hint, isNull);
    expect(server.rpc.count('review.signal.list'), 0);

    await corner.chooseInMenu('helper_corner_all');
    await corner.waitForPause();
    expect(corner.hint, isNotNull);
    await corner.chooseInMenu('helper_corner_none');
    expect(corner.hint, isNull);
    expect(saved(app)['level'], 'none');
  }, variant: _desktop);

  testWidgets('it says nothing in the evening', (tester) async {
    final (_, corner) = await open(
      tester,
      prepare: (s) {
        _late(s);
        s.now = DateTime(2026, 3, 20, 21);
      },
    );
    await corner.waitForPause();
    expect(corner.hint, isNull);
    server.now = DateTime(2026, 3, 21, 8);
    await corner.character.hover();
    await corner.waitForPause();
    expect(corner.hint, isNotNull);
  }, variant: _desktop);

  testWidgets('three hints are enough for a day', (tester) async {
    final (_, corner) = await open(
      tester,
      habits: {..._met, 'said': 3, 'saidOn': '2026-03-20'},
      prepare: _late,
    );
    await corner.waitForPause();
    expect(corner.hint, isNull);
  }, variant: _desktop);

  testWidgets('put off twice in a row, it rests for a week', (tester) async {
    const key = 'task.vat.declaration';
    final (app, corner) = await open(
      tester,
      habits: {
        ..._met,
        'later': {key: 1},
      },
      prepare: _late,
    );
    await corner.waitForPause();
    await corner.closeButton.tap();
    expect(saved(app)['later'], isNull);
    expect(saved(app)['rests'], {key: '2026-03-27'});
  }, variant: _desktop);

  testWidgets('the urgent alone: an ordinary document gets no offer', (
    tester,
  ) async {
    final (_, corner) = await open(
      tester,
      location: '/documents/$invoiceId',
      habits: {..._met, 'level': 'important'},
      prepare: (s) => s.rpc.onValue('doc.get', invoiceJson(status: 'DRAFT')),
    );
    await corner.waitForPause();
    expect(corner.hint, isNull);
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
