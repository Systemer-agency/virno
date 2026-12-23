// Tests the motion of dialogs («Рух» and «Діалоги»): on a desktop a window
// grows in slightly and fades out; on a phone a dialog that is a page slides up
// from the bottom edge and back down, and a short question stays a window. With
// «less motion» everything is in place immediately, and the keyboard never
// waits for the motion.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

const _desktop = Size(1440, 900);

/// The answer of the last dialog; `#open` while it is on screen.
Object? _answer;

Future<ScreenHarness> _pump(
  WidgetTester tester, {
  Size window = _desktop,
}) async {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  _answer = null;
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: const Scaffold(body: SizedBox.expand()),
    ),
  );
  return ScreenHarness(tester);
}

BuildContext _context(ScreenHarness screen) =>
    screen.first(WidgetHarness.ofType<Scaffold>()).element;

/// Opens [builder] through the seam and pumps the first frame only.
Future<void> _open(ScreenHarness screen, WidgetBuilder builder) async {
  _answer = #open;
  showAppDialog<Object>(
    _context(screen),
    builder: builder,
  ).then((v) => _answer = v).ignore();
  await screen.pump();
}

Duration _ms(int ms) => Duration(milliseconds: ms);

/// A dialog with a field and «Записати»: the field takes the focus.
AppDialog _form(BuildContext context) => AppDialog(
  key: const Key('d'),
  title: 'Нова ставка податку',
  primary: DialogPrimary.button(
    onPressed: () => Navigator.of(context).pop('saved'),
    label: const Text('Записати'),
  ),
  child: const TextField(
    key: Key('field'),
    autofocus: true,
    decoration: InputDecoration(labelText: 'Назва'),
  ),
);

void main() {
  testWidgets('a window grows in from a little smaller and fades in over '
      'dialogOpen, then fades out over dialogClose', (tester) async {
    final screen = await _pump(tester);
    await _open(screen, _form);
    final motion = screen.dialogMotion;
    expect(motion.motion, DialogMotionKind.pop);
    expect(motion.opacity, 0);
    expect(motion.scale, DsMotion.dialogScale);

    await screen.pump(DsDuration.dialogOpen ~/ 2);
    expect(motion.opacity, inExclusiveRange(0.5, 1));
    expect(motion.scale, inExclusiveRange(DsMotion.dialogScale, 1));

    await screen.pump(DsDuration.dialogOpen ~/ 2);
    expect(motion.atRest, isTrue);

    await screen.keys.escape();
    expect(_answer, isNull);
  });

  testWidgets('the window goes away in dialogClose: shrinking a little and '
      'fading', (tester) async {
    final screen = await _pump(tester);
    await _open(screen, _form);
    await screen.settle();
    await screen.keys.send(LogicalKeyboardKey.escape);
    await screen.pump();
    await screen.pump(DsDuration.dialogClose ~/ 2);
    final motion = screen.dialogMotion;
    expect(motion.opacity, inExclusiveRange(0, 1));
    expect(motion.scale, inExclusiveRange(DsMotion.dialogScale, 1));
    await screen.pump(DsDuration.dialogClose ~/ 2 + _ms(1));
    expect(screen.dialogCount, 0);
  });

  testWidgets('on a phone a dialog that is a page slides up from the bottom '
      'over sheetOpen, opaque, and back down over sheetClose', (tester) async {
    final screen = await _pump(tester, window: WindowSize.phone);
    await _open(screen, _form);
    final motion = screen.dialogMotion;
    expect(motion.motion, DialogMotionKind.sheet);
    expect(motion.slide, 1);
    expect(motion.opacity, 1);

    await screen.pump(DsDuration.sheetOpen ~/ 2);
    expect(motion.slide, inExclusiveRange(0, 0.5));
    expect(motion.opacity, 1);
    // Mid-way the page is still below its place: its top edge is down.
    expect(screen.dialog.frameRect.top, greaterThan(0));

    await screen.pump(DsDuration.sheetOpen ~/ 2);
    expect(motion.atRest, isTrue);
    expect(screen.dialog.isPage, isTrue);
    expect(screen.dialog.fillsWindow, isTrue);

    await screen.keys.send(LogicalKeyboardKey.escape);
    await screen.pump();
    await screen.pump(DsDuration.sheetClose ~/ 2);
    expect(motion.slide, inExclusiveRange(0, 1));
    expect(motion.opacity, 1);
    await screen.pump(DsDuration.sheetClose ~/ 2 + _ms(1));
    expect(screen.dialogCount, 0);
  });

  testWidgets('a short question of a phone stays a window and keeps the time '
      'of a window, though the route of a phone runs longer', (tester) async {
    final screen = await _pump(tester, window: WindowSize.phone);
    _answer = #open;
    showConfirmDialog(
      _context(screen),
      title: 'Позначити на вилучення?',
      message: 'Документ буде позначено на вилучення.',
      confirmLabel: 'Позначити на вилучення',
    ).then((v) => _answer = v).ignore();
    await screen.pump();
    final motion = screen.dialogMotion;
    expect(motion.motion, DialogMotionKind.pop);
    expect(motion.opacity, 0);
    await screen.pump(DsDuration.dialogOpen);
    expect(motion.atRest, isTrue);
    expect(screen.dialog.isPage, isFalse);
    expect(screen.dialog.fillsWindow, isFalse);
  });

  testWidgets('with «less motion» the dialog is in place in the first frame '
      'and gone in the next', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    for (final window in [_desktop, WindowSize.phone]) {
      final screen = await _pump(tester, window: window);
      await _open(screen, _form);
      await screen.pump();
      expect(screen.dialogMotion.atRest, isTrue);
      await screen.keys.send(LogicalKeyboardKey.escape);
      await screen.pump();
      await screen.pump();
      expect(screen.dialogCount, 0);
    }
  });

  testWidgets('the keyboard does not wait for the motion: the field has the '
      'focus in the first frame and what is typed lands in it', (tester) async {
    for (final window in [_desktop, WindowSize.phone]) {
      final screen = await _pump(tester, window: window);
      await _open(screen, _form);
      await screen.pump();
      final field = screen.dialog.textFieldLabelled('Назва');
      expect(screen.focusInside<TextField>(), isTrue);
      expect(screen.dialogMotion.atRest, isFalse);
      await screen.keys.typeAtCaret('ПДВ', settle: false);
      await screen.pump();
      expect(screen.dialogMotion.atRest, isFalse);
      await screen.settle();
      expect(field.text, 'ПДВ');
      await screen.keys.escape();
    }
  });

  testWidgets('a card of the cascade grows from the middle of its top edge; '
      'on a phone it slides up as a page', (tester) async {
    for (final (window, kind) in [
      (_desktop, DialogMotionKind.pop),
      (WindowSize.phone, DialogMotionKind.sheet),
    ]) {
      final screen = await _pump(tester, window: window);
      showAppCard<Object>(
        _context(screen),
        builder: (context) => AppCard(
          title: 'Контрагент: створення',
          onClose: () => Navigator.of(context).pop(),
          child: const SizedBox(height: 120),
        ),
      ).ignore();
      await screen.pump();
      final motion = screen.dialogMotion;
      expect(motion.motion, kind);
      if (kind == DialogMotionKind.pop) {
        expect(motion.origin.y, lessThan(0));
      }
      await screen.settle();
      expect(motion.atRest, isTrue);
      await screen.keys.escape();
    }
  });

  testWidgets('the calendar of a date field moves as a window', (tester) async {
    final screen = await _pump(tester);
    showAppDatePicker(
      context: _context(screen),
      initialDate: DateTime(2026, 3, 15),
    ).ignore();
    await screen.pump();
    final motion = screen.dialogMotion;
    expect(motion.motion, DialogMotionKind.pop);
    expect(motion.opacity, 0);
    await screen.settle();
    expect(motion.atRest, isTrue);
    expect(screen.datePicker.exists, isTrue);
  });

  testWidgets('out of a route of the seam the container stands still', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const DialogTransition(
        kind: DialogMotionKind.sheet,
        child: SizedBox(width: 100, height: 100),
      ),
    );
    expect(screen.first(DialogTransitionHarness.kind).atRest, isTrue);
  });
}
