// Drives the «Потребує уваги» block of a section's workplace.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/sections/section_page/attention_block/attention_block.dart';

import '../../../../harness_core/harness.dart';

class AttentionBlockHarness extends Harness {
  AttentionBlockHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AttentionBlockHarness>(
    'блок «Потребує уваги»',
    _isBlock,
    AttentionBlockHarness.new,
  );

  static bool _isBlock(Widget w) => w is AttentionBlock;

  /// The tiles in their order.
  List<SignalTileHarness> get tiles => all(SignalTileHarness.kind);

  /// The tile names, in order.
  List<String> get labels => [for (final t in tiles) t.label];

  /// The tile of the signal [code] (key `ws-signal-<code>`).
  SignalTileHarness tile(String code) =>
      byKey(SignalTileHarness.kind, Key('ws-signal-$code'));

  /// «Усе гаразд» when every signal is zero.
  WidgetHarness get allGood =>
      byKey(WidgetHarness.kind, const Key('ws-all-good'));

  /// «Рахується: «…»»: signals with no number yet.
  WidgetHarness get countingLine =>
      byKey(WidgetHarness.kind, const Key('ws-counting'));

  /// The empty place before the first answer.
  WidgetHarness get firstCount =>
      byKey(WidgetHarness.kind, const Key('ws-first-count'));

  /// «Без зауважень: «…». Рахується: «…»»: the signals without a tile, listed
  /// under the tiles.
  WidgetHarness get zeroLine =>
      byKey(WidgetHarness.kind, const Key('ws-signals-zero'));

  /// «Ще N».
  ButtonHarness get more => button(const Key('ws-signals-more'));

  /// The error of the whole block.
  ErrorPanelHarness get error => first(ErrorPanelHarness.kind);

  /// The label of the tile that has the keyboard, or `null` if none does.
  String? get focusedLabel {
    for (final t in tiles) {
      if (t.hasFocus) return t.label;
    }
    return null;
  }

  /// The number of tiles in the first row.
  int get firstRowCount {
    final tops = [for (final t in tiles) t.rect.top];
    return tops.where((t) => t == tops.first).length;
  }
}
