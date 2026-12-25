import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `StatusGlyph`: the picture of a state.
class StatusGlyphHarness extends Harness {
  StatusGlyphHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<StatusGlyphHarness>(
    'значок стану',
    _isGlyph,
    StatusGlyphHarness.new,
  );

  static bool _isGlyph(Widget w) => w is StatusGlyph;

  /// The check mark it draws; `null` for any other state.
  CheckMarkHarness? get check => all(CheckMarkHarness.kind).firstOrNull;

  /// The icon it draws; `null` for «done».
  Icon? get icon {
    final icons = inside(find.byType(Icon)).evaluate();
    return icons.isEmpty ? null : icons.first.widget as Icon;
  }
}
