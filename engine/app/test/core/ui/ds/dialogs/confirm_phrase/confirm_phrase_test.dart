// Tests `DsConfirmPhrase`: the text to retype in a confirmation is a selectable
// sample, and «Копіювати» puts it into the clipboard, says so and moves the
// focus on.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import 'confirm_phrase_harness.dart';

Future<void> _pump(WidgetTester tester, {VoidCallback? onCopied}) =>
    tester.pumpWidget(
      MaterialApp(
        theme: AppTheme.of(),
        home: Scaffold(
          body: Padding(
            padding: const EdgeInsets.all(16),
            child: DsConfirmPhrase(
              lead: 'Щоб підтвердити, введіть назву бази:',
              phrase: 'Демо: ТОВ «Приклад Трейд» (торгівля)',
              copiedMessage: 'Назву скопійовано',
              onCopied: onCopied,
            ),
          ),
        ),
      ),
    );

DsConfirmPhraseHarness _phrase(WidgetTester tester) =>
    ScreenHarness(tester).single(DsConfirmPhraseHarness.kind);

void main() {
  testWidgets('the sample is selectable text and «Копіювати» copies it', (
    tester,
  ) async {
    final clipboard = ClipboardFake(tester);
    var copied = 0;
    await _pump(tester, onCopied: () => copied++);
    final phrase = _phrase(tester);
    expect(phrase.lead, 'Щоб підтвердити, введіть назву бази:');
    expect(phrase, showsText('Щоб підтвердити, введіть назву бази:'));
    expect(phrase.phrase, 'Демо: ТОВ «Приклад Трейд» (торгівля)');
    expect(phrase.isSelectable, isTrue);
    expect(phrase.copyButton.text, 'Копіювати');

    await phrase.copy();
    expect(clipboard.copied, ['Демо: ТОВ «Приклад Трейд» (торгівля)']);
    expect(copied, 1);
    expect(ScreenHarness(tester), showsText('Назву скопійовано'));
  });

  testWidgets('«Копіювати» is reached with Tab and pressed with Enter', (
    tester,
  ) async {
    final clipboard = ClipboardFake(tester);
    await _pump(tester);
    final phrase = _phrase(tester);
    // The sample itself is text, not a stop of the keyboard.
    final keys = ScreenHarness(tester).keys;
    await keys.tab();
    expect(phrase.copyButton.hasFocus, isTrue);
    await keys.press(LogicalKeyboardKey.enter);
    expect(clipboard.copied, ['Демо: ТОВ «Приклад Трейд» (торгівля)']);
  });
}
