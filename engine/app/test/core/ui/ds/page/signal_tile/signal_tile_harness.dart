import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `SignalTile`, a «Потребує уваги» tile on a section workplace.
class SignalTileHarness extends Harness {
  SignalTileHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SignalTileHarness>(
    'плитка «Потребує уваги»',
    _isTile,
    SignalTileHarness.new,
  );

  static bool _isTile(Widget w) => w is SignalTile;

  SignalTile get _tile => widgetAs<SignalTile>();

  String get label => _tile.label;
  SignalTileState get state => _tile.state;
  StatusTone get tone => _tile.tone;

  /// The number shown; `null` if there is none (it failed).
  String? get number {
    final c = keyed(const Key('signal-count'));
    return c.evaluate().isEmpty
        ? null
        : WidgetHarness(tester, c, 'число').value;
  }

  /// The sentence under the name (or «Не вдалося порахувати»).
  String? get sentence {
    final t = keyed(const Key('signal-text'));
    return t.evaluate().isEmpty
        ? null
        : WidgetHarness(tester, t, 'пояснення').value;
  }

  /// «Повторити» of a failed tile.
  ButtonHarness get retryButton => button(const Key('signal-retry'));

  /// «ⓘ»: what the signal counts.
  ToolbarIconButtonHarness get explainButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('signal-explain'));

  /// The label the screen reader reads.
  String get semanticLabel =>
      all(WidgetHarness.ofType<Semantics>())
          .map((s) => s.widgetAs<Semantics>().properties.label)
          .whereType<String>()
          .firstOrNull ??
      '';

  double get height => size.height;

  /// «›» of a row of a phone.
  bool get hasChevron =>
      keyed(const Key('signal-chevron')).evaluate().isNotEmpty;

  /// The maximum number of lines for the name (`null` means no limit).
  int? get nameMaxLines => tester
      .widget<Text>(find.descendant(of: root, matching: find.text(label)).first)
      .maxLines;
}
