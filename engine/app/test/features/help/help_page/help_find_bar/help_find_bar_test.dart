import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_help.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/test_app.dart';
import '../help_page_harness.dart';

// Tests the search on the open page of the help: Ctrl+F opens the bar at the
// top right of the text, with «3 з 12»; Enter / F3 go on, Shift+Enter /
// Shift+F3 go back, Esc closes it and gives the keyboard back to the text;
// Ctrl+Shift+F opens the search of the whole help.

/// A page with «накладна» far apart: the third one is far below the first
/// screen.
String _page() {
  final filler = [
    for (var i = 0; i < 40; i++) 'Абзац $i про облік товарів і послуг.',
  ].join('\n\n');
  return '---\nid: about\ntitle: Про тестову версію\norder: 0\n---\n\n'
      '## Що це\n\nПодаткова НАКЛАДНА складається за першою подією.\n\n'
      '| Документ | Що |\n|---|---|\n| Накладна | рахунок 361 |\n\n'
      '## Далі\n\n$filler\n\n'
      '## Наприкінці\n\nЗареєстрована накладна і Компʼютер.\n';
}

Future<(TestApp, HelpPageHarness)> _open(WidgetTester tester) async {
  final app = await pumpApp(
    tester,
    standardRpc(),
    location: '/help/about',
    help: FakeHelpSource({'about': _page()}),
  );
  return (app, app.harness(HelpPageHarness.kind));
}

void main() {
  testWidgets('Ctrl+F opens the bar with the keyboard in it; typing lights '
      'every match, «1 з 3», the current one in the view', (tester) async {
    final (_, help) = await _open(tester);
    expect(help.pageHasFocus, isTrue);
    await help.findByKey();
    final bar = help.findBar;
    expect(bar.exists, isTrue);
    expect(bar.fieldHasFocus, isTrue);
    expect(bar.counter, '');
    await bar.type('накладна');
    // The case does not matter: the paragraph, the cell of the table and
    // the end of the page.
    expect(bar.counter, '1 з 3');
    expect(help.found?.current, 'НАКЛАДНА');
    expect(help.litMatches, greaterThanOrEqualTo(2));
    expect(help.currentMatchInView, isTrue);
  });

  testWidgets('Enter and F3 — the next match, Shift+Enter and Shift+F3 — the '
      'previous one, round the end; the page scrolls to the one far below', (
    tester,
  ) async {
    final (_, help) = await _open(tester);
    await help.findByKey();
    final bar = help.findBar;
    await bar.type('накладна');
    await bar.enter();
    expect(bar.counter, '2 з 3');
    expect(help.found?.current, 'Накладна');
    await bar.f3();
    expect(bar.counter, '3 з 3');
    expect(help.found?.current, 'накладна');
    // The third is far below the first screen: the page came to it.
    expect(help.currentMatchInView, isTrue);
    await bar.enter();
    expect(bar.counter, '1 з 3');
    await bar.shiftEnter();
    expect(bar.counter, '3 з 3');
    await bar.shiftF3();
    expect(bar.counter, '2 з 3');
    // The buttons do the same.
    await bar.nextButton.tap();
    expect(bar.counter, '3 з 3');
    await bar.previousButton.tap();
    expect(bar.counter, '2 з 3');
  });

  testWidgets('the page glides to a match out of sight (DsDuration.scroll, '
      'DsMotion.standard); F3 during the motion is not held: the page turns '
      'to the next match from where it is', (tester) async {
    final (_, help) = await _open(tester);
    await help.findByKey();
    final bar = help.findBar;
    await bar.type('накладна');
    await bar.enter();
    expect(bar.counter, '2 з 3');
    final start = help.pageOffset;
    HarnessSettle.oneFrame();
    await bar.f3();
    // The counter does not wait for the motion.
    expect(bar.counter, '3 з 3');
    await tester.pump(const Duration(milliseconds: 16));
    final midway = help.pageOffset;
    expect(midway, greaterThan(start));
    await tester.pump(DsDuration.scroll ~/ 4);
    expect(help.pageOffset, greaterThan(midway));
    expect(help.currentMatchInView, isFalse);
    // F3 in the middle of the motion wraps around the end to the first match,
    // and the page goes back up to it.
    final going = help.pageOffset;
    await bar.f3();
    expect(bar.counter, '1 з 3');
    await tester.pumpAndSettle();
    expect(help.pageOffset, lessThan(going));
    expect(help.currentMatchInView, isTrue);
    expect(help.found?.current, 'НАКЛАДНА');
  });

  testWidgets('without the animations of the system the page is at the '
      'match at once', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final (_, help) = await _open(tester);
    await help.findByKey();
    final bar = help.findBar;
    await bar.type('накладна');
    await bar.enter();
    HarnessSettle.oneFrame();
    await bar.f3();
    await tester.pump();
    expect(bar.counter, '3 з 3');
    expect(help.currentMatchInView, isTrue);
  });

  testWidgets('Esc closes the bar and gives the keyboard back to the text; '
      'F3 works from the text too; Ctrl+F again selects what was typed', (
    tester,
  ) async {
    final (app, help) = await _open(tester);
    await help.findByKey();
    await help.findBar.type('накладна');
    await help.findBar.keys.escape();
    expect(help.findBar.exists, isFalse);
    expect(help.found, isNull);
    expect(help.litMatches, 0);
    expect(help.pageHasFocus, isTrue);
    // Esc closed the search, not the page.
    expect(app.location, '/help/about');
    // Opened again, the field holds the same text, selected, so typing replaces
    // it.
    await help.findByKey();
    expect(help.findBar.query, 'накладна');
    expect(help.findBar.counter, '1 з 3');
    // From the text too (F6 to the contents, F6 back to the text), F3 goes on
    // and Esc closes.
    await help.switchPane();
    await help.switchPane();
    expect(help.pageHasFocus, isTrue);
    await help.findNext();
    expect(help.findBar.counter, '2 з 3');
    await help.findPrevious();
    expect(help.findBar.counter, '1 з 3');
    await help.escape();
    expect(help.findBar.exists, isFalse);
    expect(app.location, '/help/about');
  });

  testWidgets('the rule of every search: «компʼютер» finds «Компʼютер» '
      'written with another apostrophe; nothing found — «Немає збігів»', (
    tester,
  ) async {
    final (_, help) = await _open(tester);
    await help.findByKey();
    await help.findBar.type("КОМП'ЮТЕР");
    expect(help.findBar.counter, '1 з 1');
    await help.findBar.type('бухгалтерія');
    expect(help.findBar.counter, 'Немає збігів');
    expect(help.findBar.nextButton.isEnabled, isFalse);
  });

  testWidgets('Ctrl+Shift+F — the search of the whole help, not the bar', (
    tester,
  ) async {
    final (_, help) = await _open(tester);
    await help.searchByKey();
    expect(help.searchHasFocus, isTrue);
    expect(help.findBar.exists, isFalse);
  });

  testWidgets('«Знайти на сторінці» in the title opens the bar with a finger '
      'on a phone: it has no Ctrl+F; its tooltip names no key', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/help/about',
      help: FakeHelpSource({'about': _page()}),
      window: WindowSize.phone,
    );
    final help = app.harness(HelpPageHarness.kind);
    expect(help.findBar.exists, isFalse);
    await help.findOnPageButton.touch();
    expect(help.findOnPageButton.tooltip, 'Знайти на сторінці');
    final bar = help.findBar;
    expect(bar.exists, isTrue);
    expect(bar.fieldHasFocus, isTrue);
    await bar.type('накладна');
    expect(bar.counter, '1 з 3');
  });

  testWidgets('for the mouse the same button is there, its tooltip names '
      'Ctrl+F', (tester) async {
    final (_, help) = await _open(tester);
    expect(help.findOnPageButton.tooltip, 'Знайти на сторінці (Ctrl+F)');
    await help.findOnPageButton.tap();
    expect(help.findBar.exists, isTrue);
    expect(help.findBar.fieldHasFocus, isTrue);
  });

  group('typed at once after the key (web, «ндфо» became «дфо»)', () {
    setUp(() {
      // The browser's text input is not the field's yet.
      refKeepsTypedKeys = true;
      final hasFocus = browserTextFieldHasFocus;
      browserTextFieldHasFocus = () => false;
      addTearDown(() {
        refKeepsTypedKeys = kIsWeb;
        browserTextFieldHasFocus = hasFocus;
      });
    });

    testWidgets('Ctrl+F: the bar comes a frame later, every letter is in '
        'its field', (tester) async {
      final (_, help) = await _open(tester);
      await help.findAndType('накладна');
      expect(help.findBar.fieldHasFocus, isTrue);
      expect(help.findBar.query, 'накладна');
      expect(help.findBar.counter, '1 з 3');
    });

    testWidgets('Ctrl+F once more: the letters replace the query', (
      tester,
    ) async {
      final (_, help) = await _open(tester);
      await help.findAndType('податкова');
      await help.findAndType('накладна');
      expect(help.findBar.query, 'накладна');
    });

    testWidgets('Ctrl+Shift+F: every letter is in the search of the help', (
      tester,
    ) async {
      final (_, help) = await _open(tester);
      await help.searchAndType('ндфо');
      expect(help.searchHasFocus, isTrue);
      expect(help.searchField.text, 'ндфо');
    });
  });

  testWidgets('on a phone the bar takes the width of the window over the '
      'text', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/help/about',
      help: FakeHelpSource({'about': _page()}),
      window: WindowSize.phone,
    );
    final help = app.harness(HelpPageHarness.kind);
    await help.findByKey();
    final bar = help.findBar;
    expect(bar.exists, isTrue);
    expect(
      bar.rect.width,
      greaterThanOrEqualTo(WindowSize.phone.width - 2 * DsPage.gutter),
    );
    await bar.type('накладна');
    expect(bar.counter, '1 з 3');
  });
}
