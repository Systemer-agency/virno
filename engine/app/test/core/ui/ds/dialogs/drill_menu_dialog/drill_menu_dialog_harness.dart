import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DrillMenuDialog`: a short menu, ↑↓ and Enter.
class DrillMenuDialogHarness extends AppDialogHarness {
  DrillMenuDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DrillMenuDialogHarness>(
    'меню',
    _isDrill,
    DrillMenuDialogHarness.new,
  );

  static bool _isDrill(Widget w) => w is DrillMenuDialog;

  /// The entries, in order.
  List<DrillMenuEntryHarness> get entries => all(DrillMenuEntryHarness.kind);

  List<String> get labels => [for (final e in entries) e.label];

  /// The headings of the groups.
  List<String> get headings => [
    for (final e in descendantsOf(element))
      if (e.widget is DrillMenuHeading) (e.widget as DrillMenuHeading).text,
  ];

  /// The entry [label].
  DrillMenuEntryHarness entry(String label) => where(
    DrillMenuEntryHarness.kind,
    (e) => e.label == label,
    what: '«$label»',
  );

  /// The entry marked ✓ (`selected`), if any.
  String? get selectedLabel {
    for (final e in entries) {
      if (e.isSelected) return e.label;
    }
    return null;
  }

  /// The entry that has the focus.
  String? get focusedLabel {
    for (final e in entries) {
      if (e.hasFocus) return e.label;
    }
    return null;
  }

  /// Clicks the entry [label].
  Future<void> choose(String label) => entry(label).tap();
}

/// `DrillMenuEntry`: a row of a menu dialog.
class DrillMenuEntryHarness extends Harness {
  DrillMenuEntryHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DrillMenuEntryHarness>(
    'пункт меню',
    _isEntry,
    DrillMenuEntryHarness.new,
  );

  static bool _isEntry(Widget w) => w is DrillMenuEntry;

  String get label => widgetAs<DrillMenuEntry>().label;
  String? get subtitle => widgetAs<DrillMenuEntry>().subtitle;
  bool get isSelected => widgetAs<DrillMenuEntry>().selected;
  bool get isHighlighted => widgetAs<DrillMenuEntry>().highlighted;
}

/// `DrillMenuHeading`: a group heading of a drill menu.
class DrillMenuHeadingHarness extends Harness {
  DrillMenuHeadingHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DrillMenuHeadingHarness>(
    'заголовок групи меню',
    _isHeading,
    DrillMenuHeadingHarness.new,
  );

  static bool _isHeading(Widget w) => w is DrillMenuHeading;

  /// The colour of the heading text (the primary colour).
  Color? get color =>
      first(WidgetHarness.ofType<Text>()).widgetAs<Text>().style?.color;
}
