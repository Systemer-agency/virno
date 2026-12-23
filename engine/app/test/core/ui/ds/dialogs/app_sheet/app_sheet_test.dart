// Tests the bottom sheet of a phone («Нижній аркуш»): it sits at the bottom
// edge, is as high as its content, slides up and back down, and gives the first
// entry the focus immediately. A pull or a flick down, a tap on the handle, Esc
// and the system «Назад» close it; after a short pull it goes back up. On a
// desktop it is a dialog window.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// The answer of the sheet; `#open` while it is on screen.
Object? _answer;

Future<ScreenHarness> _open(
  WidgetTester tester, {
  Size window = WindowSize.phone,
  bool settle = true,
}) async {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: const Scaffold(body: SizedBox.expand()),
    ),
  );
  final screen = ScreenHarness(tester);
  _answer = #open;
  showAppDialog<String>(
    screen.first(WidgetHarness.ofType<Scaffold>()).element,
    builder: (context) => AppSheet(
      title: 'Створити',
      semanticsId: 'create',
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final (i, label) in [
            'Реалізація товарів і послуг',
            'Надходження товарів і послуг',
            'Рахунок покупцю',
          ].indexed)
            ListTile(
              key: Key('row-$i'),
              autofocus: i == 0,
              title: Text(label),
              onTap: () => Navigator.of(context).pop(label),
            ),
        ],
      ),
    ),
  ).then((v) => _answer = v).ignore();
  await screen.pump();
  if (settle) await screen.settle();
  return screen;
}

void main() {
  testWidgets('on a phone it stands at the bottom edge, as high as its '
      'content, rounded at the top, with the handle and the title', (
    tester,
  ) async {
    final screen = await _open(tester);
    final sheet = screen.sheet;
    expect(sheet.isWindow, isFalse);
    expect(sheet.title, 'Створити');
    final rect = sheet.sheetRect;
    expect(rect.bottom, WindowSize.phone.height);
    expect(rect.width, WindowSize.phone.width);
    expect(rect.top, greaterThan(WindowSize.phone.height / 2));
    expect(sheet.handle.isVisible, isTrue);
    expect(sheet, showsText('Створити'));
    expect(screen.hasId('dialog:create'), isTrue);
    expect(screen.semanticsIsButton('action:dismiss'), isTrue);
  });

  testWidgets('it slides up with the route and the first entry has the '
      'focus in the first frame: Enter chooses it before the motion ends', (
    tester,
  ) async {
    final screen = await _open(tester, settle: false);
    final sheet = screen.sheet;
    expect(sheet.motion.motion, DialogMotionKind.sheet);
    await screen.pump(DsDuration.sheetOpen ~/ 2);
    expect(sheet.motion.slide, inExclusiveRange(0, 1));
    expect(sheet.sheetRect.bottom, greaterThan(WindowSize.phone.height));
    expect(screen.focusInside<ListTile>(), isTrue);
    await screen.keys.enter();
    expect(_answer, 'Реалізація товарів і послуг');
  });

  testWidgets('pulled down by the handle past a third of its height it '
      'closes with nothing; a short pull goes back up', (tester) async {
    final screen = await _open(tester);
    final sheet = screen.sheet;
    final rest = sheet.sheetRect;
    await sheet.pullDown(rest.height * 0.15);
    expect(_answer, #open);
    expect(sheet.sheetRect, rest);

    await sheet.pullDown(rest.height * 0.5);
    expect(_answer, isNull);
    expect(screen.has(AppSheetHarness.kind), isFalse);
  });

  testWidgets('the sheet follows the finger while it is pulled', (
    tester,
  ) async {
    final screen = await _open(tester);
    final sheet = screen.sheet;
    final rest = sheet.sheetRect;
    await sheet.pullDown(rest.height * 0.2, settle: false);
    expect(sheet.sheetRect.top, greaterThan(rest.top));
    await screen.settle();
    expect(sheet.sheetRect, rest);
  });

  testWidgets('a quick flick down closes it however short', (tester) async {
    final screen = await _open(tester);
    await screen.sheet.flickDown(60);
    expect(_answer, isNull);
  });

  testWidgets('content that does not scroll pulls the sheet too', (
    tester,
  ) async {
    final screen = await _open(tester);
    final sheet = screen.sheet;
    await sheet.pullContent(sheet.sheetRect.height * 0.6);
    expect(_answer, isNull);
  });

  testWidgets('a tap on the handle, Esc and the system «Назад» close it', (
    tester,
  ) async {
    var screen = await _open(tester);
    await screen.sheet.handle.tap();
    expect(_answer, isNull);

    screen = await _open(tester);
    await screen.keys.escape();
    expect(_answer, isNull);

    screen = await _open(tester);
    await screen.sheet.systemBack();
    expect(_answer, isNull);
  });

  testWidgets('with «less motion» it is in place at once and a short pull '
      'goes back at once', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final screen = await _open(tester, settle: false);
    await screen.pump();
    final sheet = screen.sheet;
    expect(sheet.motion.atRest, isTrue);
    final rest = sheet.sheetRect;
    await sheet.pullDown(rest.height * 0.15, settle: false);
    await screen.pump();
    expect(sheet.sheetRect, rest);
  });

  testWidgets('on a tablet and a desktop it is a dialog window with the same '
      'title and «Закрити»', (tester) async {
    for (final window in [WindowSize.tablet, const Size(1440, 900)]) {
      final screen = await _open(tester, window: window);
      final sheet = screen.sheet;
      expect(sheet.isWindow, isTrue);
      expect(sheet.window.title, 'Створити');
      expect(sheet.window.isPage, isFalse);
      expect(screen.hasId('dialog:create'), isTrue);
      await sheet.window.dismiss();
      expect(_answer, isNull);
    }
  });

  testWidgets('arrows move between the entries', (tester) async {
    final screen = await _open(tester);
    await screen.keys.send(LogicalKeyboardKey.arrowDown);
    await screen.keys.enter();
    expect(_answer, 'Надходження товарів і послуг');
  });
}
