// Tests `MarkupEditor` and `showMarkupEditor`, the full-window editor of
// screenshot marks: the tools are chosen by click and by 1/2/3; a drag draws an
// arrow, an oval or a rectangle at the spot of the picture under the mouse (in
// picture pixels at any scale); Ctrl+Z, «Очистити», and keeping the marks on
// Esc and «Готово» work; and the picture refills the window as the window
// changes.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../../../../support/dialog_host.dart';
import '../../../../../support/png.dart';

/// Matches a mark to within one pixel, since the drag goes through screen
/// points.
Matcher _mark(MarkTool tool, Offset from, Offset to) => isA<ScreenshotMark>()
    .having((m) => m.tool, 'tool', tool)
    .having((m) => m.from.dx, 'from.dx', closeTo(from.dx, 1))
    .having((m) => m.from.dy, 'from.dy', closeTo(from.dy, 1))
    .having((m) => m.to.dx, 'to.dx', closeTo(to.dx, 1))
    .having((m) => m.to.dy, 'to.dy', closeTo(to.dy, 1));

/// A screenshot of a 1600 × 1000 window at a device pixel ratio of 2.
Future<Uint8List> _shot(WidgetTester tester) async =>
    (await tester.runAsync(() => solidPng(3200, 2000)))!;

void main() {
  testWidgets('opens over the whole window with the picture as large as '
      'fits; a drag draws an arrow at the place of the picture', (
    tester,
  ) async {
    final png = await _shot(tester);
    final answer = await openDialog<List<ScreenshotMark>>(
      tester,
      (c) => showMarkupEditor(c, png: png),
      window: const Size(1280, 700),
    );
    final screen = ScreenHarness(tester);
    final dialog = screen.markupDialog;
    expect(dialog.title, 'Позначити на знімку екрана');
    expect(dialog.frameRect, const Rect.fromLTWH(0, 0, 1280, 700));
    final editor = screen.markupEditor;
    final canvas = editor.canvas;
    expect(canvas.isDrawable, isTrue);
    // The picture keeps its proportions and touches the edges of its place.
    final place = canvas.rect;
    final picture = canvas.pictureRect;
    expect(picture.width / picture.height, closeTo(1.6, 0.01));
    expect(
      picture.height == place.height || picture.width == place.width,
      isTrue,
      reason: '$picture in $place',
    );
    // The header, the tools and the buttons take the rest.
    expect(picture.height, greaterThan(0.65 * 700));
    expect(editor.tool, 'Стрілка (1)');
    expect(editor.marks, isEmpty);
    expect(editor.undoButton.isEnabled, isFalse);
    expect(editor.clearButton.isEnabled, isFalse);
    expect(editor.tools.labels, ['Стрілка (1)', 'Овал (2)', 'Прямокутник (3)']);

    await editor.draw(const Offset(400, 300), const Offset(1600, 1200));
    expect(editor.marks, [
      _mark(MarkTool.arrow, const Offset(400, 300), const Offset(1600, 1200)),
    ]);
    // The screen point under the mouse is that pixel of the picture.
    expect(canvas.scale, lessThan(1));
    expect(editor.status, 'Позначок: 1');
    expect(editor.undoButton.isEnabled, isTrue);
    expect(answer.closed, isFalse);
  });

  testWidgets('1, 2, 3 choose the tool; an oval and a rectangle', (
    tester,
  ) async {
    final png = await _shot(tester);
    await openDialog<List<ScreenshotMark>>(
      tester,
      (c) => showMarkupEditor(c, png: png),
    );
    final editor = ScreenHarness(tester).markupEditor;
    await editor.keys.press(LogicalKeyboardKey.digit2);
    expect(editor.tool, 'Овал (2)');
    await editor.draw(const Offset(100, 100), const Offset(900, 500));
    await editor.keys.press(LogicalKeyboardKey.digit3);
    expect(editor.tool, 'Прямокутник (3)');
    await editor.draw(const Offset(2000, 1500), const Offset(1200, 800));
    await editor.keys.press(LogicalKeyboardKey.numpad1);
    expect(editor.tool, 'Стрілка (1)');
    // and by click
    await editor.chooseTool('Прямокутник (3)');
    expect(editor.tool, 'Прямокутник (3)');
    // The keyboard stays in the editor after the click.
    await editor.keys.press(LogicalKeyboardKey.digit2);
    expect(editor.tool, 'Овал (2)');
    expect(editor.marks, [
      _mark(MarkTool.oval, const Offset(100, 100), const Offset(900, 500)),
      _mark(MarkTool.rect, const Offset(2000, 1500), const Offset(1200, 800)),
    ]);
    final box = editor.marks[1].bounds;
    expect(box.left, closeTo(1200, 1));
    expect(box.top, closeTo(800, 1));
  });

  testWidgets('a click draws nothing; a drag past the edge stops at it', (
    tester,
  ) async {
    final png = await _shot(tester);
    await openDialog<List<ScreenshotMark>>(
      tester,
      (c) => showMarkupEditor(c, png: png),
    );
    final editor = ScreenHarness(tester).markupEditor;
    final canvas = editor.canvas;
    final at = canvas.toScreen(const Offset(500, 500));
    await canvas.dragOnScreen(at, at + const Offset(2, 1));
    expect(editor.marks, isEmpty);
    await editor.keys.press(LogicalKeyboardKey.digit3);
    await canvas.dragOnScreen(
      canvas.toScreen(const Offset(3000, 1800)),
      canvas.pictureRect.bottomRight + const Offset(40, 40),
    );
    expect(editor.marks, [
      _mark(MarkTool.rect, const Offset(3000, 1800), const Offset(3200, 2000)),
    ]);
  });

  testWidgets('Ctrl+Z takes back the last mark, «Очистити» all; Ctrl+Z '
      'brings them back', (tester) async {
    final png = await _shot(tester);
    await openDialog<List<ScreenshotMark>>(
      tester,
      (c) => showMarkupEditor(c, png: png),
    );
    final editor = ScreenHarness(tester).markupEditor;
    await editor.draw(const Offset(100, 100), const Offset(600, 400));
    await editor.keys.press(LogicalKeyboardKey.digit2);
    await editor.draw(const Offset(1000, 1000), const Offset(1400, 1300));
    expect(editor.marks, hasLength(2));
    await editor.undo();
    expect(editor.marks, [
      _mark(MarkTool.arrow, const Offset(100, 100), const Offset(600, 400)),
    ]);
    await editor.keys.press(LogicalKeyboardKey.digit3);
    await editor.draw(const Offset(200, 1500), const Offset(800, 1900));
    expect(editor.marks, hasLength(2));
    await editor.clear();
    expect(editor.marks, isEmpty);
    expect(editor.clearButton.isEnabled, isFalse);
    expect(editor.status, 'Перетягніть мишею, щоб позначити місце');
    // «Очистити» is taken back as one change
    await editor.undo();
    expect(editor.marks.map((m) => m.tool), [MarkTool.arrow, MarkTool.rect]);
    await editor.undo();
    await editor.undo();
    expect(editor.marks, isEmpty);
    expect(editor.undoButton.isEnabled, isFalse);
    // With nothing left to undo, Ctrl+Z does nothing.
    await editor.undo();
    expect(editor.marks, isEmpty);
  });

  testWidgets('Esc closes the editor and keeps the marks; reopened, they are '
      'there and Ctrl+Z takes them back one by one', (tester) async {
    final png = await _shot(tester);
    final answer = await openDialog<List<ScreenshotMark>>(
      tester,
      (c) => showMarkupEditor(c, png: png),
    );
    final screen = ScreenHarness(tester);
    final editor = screen.markupEditor;
    await editor.draw(const Offset(100, 100), const Offset(600, 400));
    await editor.keys.press(LogicalKeyboardKey.digit2);
    await editor.draw(const Offset(1000, 1000), const Offset(1400, 1300));
    await screen.keys.escape();
    expect(answer.closed, isTrue);
    final kept = answer.value!;
    expect(kept.map((m) => m.tool), [MarkTool.arrow, MarkTool.oval]);

    final again = await openDialog<List<ScreenshotMark>>(
      tester,
      (c) => showMarkupEditor(c, png: png, marks: kept),
    );
    final reopened = screen.markupEditor;
    expect(reopened.marks, kept);
    expect(reopened.status, 'Позначок: 2');
    await reopened.undo();
    expect(reopened.marks, [kept.first]);
    // «Готово» (Ctrl+Enter) closes the editor with the marks as they are.
    await screen.keys.submit();
    expect(again.value, [kept.first]);
  });

  testWidgets('«Готово» and the cross close it with the marks', (tester) async {
    final png = await _shot(tester);
    final answer = await openDialog<List<ScreenshotMark>>(
      tester,
      (c) => showMarkupEditor(c, png: png),
    );
    final screen = ScreenHarness(tester);
    await screen.markupEditor.draw(
      const Offset(100, 100),
      const Offset(600, 400),
    );
    expect(screen.markupDone.label, 'Готово (Ctrl+Enter)');
    await screen.markupDone.tap();
    expect(answer.value, hasLength(1));

    final closed = await openDialog<List<ScreenshotMark>>(
      tester,
      (c) => showMarkupEditor(c, png: png, marks: answer.value!),
    );
    await screen.markupDialog.closeButton.tap();
    expect(closed.value, answer.value);
  });

  testWidgets('a resized window lays the picture out again; a mark drawn '
      'after it lands on the same pixels', (tester) async {
    final png = await _shot(tester);
    await openDialog<List<ScreenshotMark>>(
      tester,
      (c) => showMarkupEditor(c, png: png),
      window: const Size(1920, 1080),
    );
    final screen = ScreenHarness(tester);
    final editor = screen.markupEditor;
    final wide = editor.canvas.pictureRect;
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pump();
    expect(screen.markupDialog.frameRect, const Rect.fromLTWH(0, 0, 1280, 700));
    final narrow = editor.canvas.pictureRect;
    expect(narrow.width, lessThan(wide.width));
    await editor.draw(const Offset(800, 500), const Offset(2400, 1500));
    expect(editor.marks, [
      _mark(MarkTool.arrow, const Offset(800, 500), const Offset(2400, 1500)),
    ]);
    tester.view.physicalSize = const Size(2560, 1440);
    await tester.pump();
    expect(editor.canvas.pictureRect.width, greaterThan(wide.width));
    expect(editor.marks, hasLength(1));
  });

  test('the line stays visible on a small preview', () {
    const pixels = Size(3200, 2000);
    // The report preview is 140 px high.
    final preview = MarkedImage.screenStrokeOf(pixels, 140 / 2000);
    expect(preview, greaterThanOrEqualTo(DsMarkup.minScreenStroke));
    // The editor on a laptop: the line of the PNG, scaled.
    expect(
      MarkedImage.screenStrokeOf(pixels, 0.4),
      closeTo(DsMarkup.strokeOf(pixels) * 0.4, 1e-9),
    );
  });
}
