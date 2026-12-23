import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import 'tooltip_escape_harness.dart';

const _entry = Key('entry');
const _inDialog = Key('in-dialog');
const _onPage = Key('on-page');

/// A page with a list (a menu), a dialog and a button, each with a hint;
/// [escape] says whether [TooltipEscape] is at the root, as in `OblikApp`.
Future<ScreenHarness> _pump(WidgetTester tester, {bool escape = true}) async {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      builder: (context, child) =>
          escape ? TooltipEscape(child: child!) : child!,
      home: Scaffold(
        body: Builder(
          builder: (context) => Row(
            children: [
              PopupMenuButton<int>(
                key: const Key('menu'),
                itemBuilder: (_) => const [
                  PopupMenuItem(
                    value: 1,
                    child: Tooltip(
                      message: '01.07.2026 — 30.09.2026',
                      child: Text('Минулий квартал', key: _entry),
                    ),
                  ),
                ],
              ),
              TextButton(
                key: const Key('dialog'),
                onPressed: () => showDialog<void>(
                  context: context,
                  builder: (_) => AlertDialog(
                    content: const Tooltip(
                      message: 'Підказка в діалозі',
                      child: Text('Текст діалогу', key: _inDialog),
                    ),
                    actions: [
                      TextButton(
                        autofocus: true,
                        onPressed: () {},
                        child: const Text('Гаразд'),
                      ),
                    ],
                  ),
                ),
                child: const Text('Діалог'),
              ),
              Tooltip(
                message: 'Підказка кнопки',
                child: TextButton(
                  key: _onPage,
                  onPressed: () {},
                  child: const Text('Кнопка'),
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  );
  return ScreenHarness(tester);
}

/// Rests the mouse over [target] past the wait of a hint.
Future<void> _rest(WidgetTester tester, WidgetHarness target) async {
  await target.hover();
  await tester.pump(DsDuration.tooltipWait);
  await tester.pumpAndSettle();
}

void main() {
  // A keyboard user opens a list while the mouse only rests where it
  // opens: the hint of the entry under the mouse shows by itself.
  Future<WidgetHarness> openListWithHint(ScreenHarness screen) async {
    await screen.byKey(WidgetHarness.kind, const Key('menu')).tap();
    final entry = screen.byKey(WidgetHarness.kind, _entry);
    await _rest(screen.tester, entry);
    expect(screen, showsText('01.07.2026 — 30.09.2026'));
    return entry;
  }

  testWidgets('one Esc closes a list with a hint shown under the mouse', (
    tester,
  ) async {
    final screen = await _pump(tester);
    final entry = await openListWithHint(screen);
    expect(await screen.first(TooltipEscapeHarness.kind).escape(), isTrue);
    expect(entry, isNotShown);
    expect(screen, hidesText('01.07.2026 — 30.09.2026'));
  });

  // Why the widget is there: without it Flutter (WidgetsApp) spends the
  // first Esc on the hint, and the list stays open.
  testWidgets('without it the first Esc only hides the hint', (tester) async {
    final screen = await _pump(tester, escape: false);
    final entry = await openListWithHint(screen);
    await screen.keys.escape();
    await tester.pumpAndSettle();
    expect(entry, isShown);
    await screen.keys.escape();
    await tester.pumpAndSettle();
    expect(entry, isNotShown);
  });

  testWidgets('one Esc closes a dialog with a hint shown under the mouse', (
    tester,
  ) async {
    final screen = await _pump(tester);
    await screen.byKey(WidgetHarness.kind, const Key('dialog')).tap();
    final text = screen.byKey(WidgetHarness.kind, _inDialog);
    await _rest(tester, text);
    expect(screen, showsText('Підказка в діалозі'));
    expect(await screen.first(TooltipEscapeHarness.kind).escape(), isTrue);
    expect(text, isNotShown);
  });

  testWidgets('nothing else to close: Esc hides the hint, as before', (
    tester,
  ) async {
    final screen = await _pump(tester);
    final button = screen.byKey(WidgetHarness.kind, _onPage);
    await _rest(tester, button);
    expect(screen, showsText('Підказка кнопки'));
    // Taken by the Esc of hints of WidgetsApp, not by this widget.
    expect(await screen.first(TooltipEscapeHarness.kind).escape(), isTrue);
    expect(screen, hidesText('Підказка кнопки'));
    expect(button, isShown);
    // No hint, so the key goes on and nothing consumes it.
    expect(await screen.first(TooltipEscapeHarness.kind).escape(), isFalse);
  });
}
