import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsConfirmPhrase`: the text to retype in a confirmation, its sample and
/// «Копіювати».
class DsConfirmPhraseHarness extends Harness {
  DsConfirmPhraseHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsConfirmPhraseHarness>(
    'фраза для підтвердження',
    _isPhrase,
    DsConfirmPhraseHarness.new,
  );

  static bool _isPhrase(Widget w) => w is DsConfirmPhrase;

  /// What to do: «Щоб підтвердити, введіть назву бази:».
  String get lead => widgetAs<DsConfirmPhrase>().lead;

  /// The sample to retype, as shown.
  WidgetHarness get sample =>
      byKey(WidgetHarness.kind, const Key('confirm-phrase'));

  /// The text of the sample ([SelectableText]: selectable with the mouse).
  String get phrase => sample.widgetAs<SelectableText>().data ?? '';

  /// Whether the sample can be selected (it is a [SelectableText]).
  bool get isSelectable => sample.element.widget is SelectableText;

  /// «Копіювати».
  ButtonHarness get copyButton =>
      byKey(ButtonHarness.kind, const Key('confirm-phrase-copy'));

  Future<void> copy() => copyButton.tap();
}

/// A fake clipboard for tests: it records what the app puts into it, and a
/// paste (Ctrl+V) takes the last text put there.
class ClipboardFake {
  ClipboardFake(WidgetTester tester) {
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      switch (call.method) {
        case 'Clipboard.setData':
          copied.add((call.arguments as Map)['text'] as String);
          return null;
        case 'Clipboard.getData':
          return copied.isEmpty ? null : {'text': copied.last};
        case 'Clipboard.hasStrings':
          return {'value': copied.isNotEmpty};
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
  }

  final copied = <String>[];
}
