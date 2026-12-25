import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/theme_picker/theme_picker.dart';

import '../../../harness_core/harness.dart';

/// Harness of `ThemePicker`, the cards of the settings (`pref-theme`): a card
/// for every theme, one of them chosen.
class ThemePickerHarness extends Harness {
  ThemePickerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ThemePickerHarness>(
    'вибір теми',
    _isPicker,
    ThemePickerHarness.new,
  );

  static bool _isPicker(Widget w) => w is ThemePicker;

  /// The accent colour of the theme the application is currently drawn in.
  Color get accent => Theme.of(element).colorScheme.primary;

  /// The cards, in order.
  List<LiftCardHarness> get cards => all(LiftCardHarness.kind);

  /// The theme names in order (for a name drawn as the logo, what a screen
  /// reader hears).
  List<String> get labels => [for (final c in cards) _nameOf(c)];

  /// The names of the cards marked as the current theme: the check mark and the
  /// edge of the accent.
  List<String> get chosen => [
    for (final c in cards)
      if (c.hasIcon(DsIcons.tick) && c.edge == accent) _nameOf(c),
  ];

  /// The name of the current theme.
  String get selectedLabel => chosen.single;

  /// The card of the theme [label].
  LiftCardHarness card(String label) =>
      where(LiftCardHarness.kind, (c) => _nameOf(c) == label, what: '«$label»');

  /// The name of the card with the keyboard; `null` if none has it.
  String? get focusedLabel {
    for (final c in cards) {
      if (c.hasFocus) return _nameOf(c);
    }
    return null;
  }

  /// Chooses the theme [label] with a click on its card.
  Future<void> select(String label) async {
    await card(label).ensureVisible();
    await card(label).tap();
  }
}

String _nameOf(Harness e) => e.has(BrandWordmarkHarness.kind)
    ? e.first(BrandWordmarkHarness.kind).label
    : e.text;

/// The list of themes on screen: the «⋮ → Тема» window (a bottom sheet on a
/// phone).
class ThemeListHarness extends Harness {
  ThemeListHarness(WidgetTester tester)
    : super(tester, ScreenHarness(tester).root, 'список тем');

  static bool _isEntry(Widget w) =>
      w.key is ValueKey<String> &&
      (w.key! as ValueKey<String>).value.startsWith('theme-option-');

  static const _entry = HarnessKind<WidgetHarness>(
    'тема у списку',
    _isEntry,
    WidgetHarness.new,
  );

  /// The entries, in order.
  List<WidgetHarness> get entries => all(_entry);

  /// The theme names in order (for a name drawn as the logo, what a screen
  /// reader hears).
  List<String> get labels => [for (final e in entries) _nameOf(e)];

  /// The names of the entries that have the current-theme check mark.
  List<String> get checked => [
    for (final e in entries)
      if (e.hasIcon(DsIcons.tick)) _nameOf(e),
  ];

  /// The names of the themes drawn as the logo in one line.
  List<String> get wordmarks => [
    for (final e in entries)
      if (e.has(BrandWordmarkHarness.kind))
        e.first(BrandWordmarkHarness.kind).label,
  ];

  /// What a screen reader hears on the entry of the theme with [code]
  /// (`option:theme-<код>`).
  String spokenOf(String code) {
    final labels = <String>[];
    void visit(SemanticsNode node) {
      if (node.label.isNotEmpty) labels.add(node.label);
      node.visitChildren((child) {
        visit(child);
        return true;
      });
    }

    visit(tester.getSemantics(idFinder('option:theme-$code')));
    return labels.join(' ');
  }

  /// The logo in the entry of the theme [label].
  BrandWordmarkHarness wordmarkOf(String label) =>
      entry(label).first(BrandWordmarkHarness.kind);

  /// Whether the list is open.
  bool get isOpen => count(_entry) > 0;

  /// The entry of the theme [label].
  WidgetHarness entry(String label) =>
      where(_entry, (e) => _nameOf(e) == label, what: '«$label»');

  /// Chooses the theme [label] with a click.
  Future<void> choose(String label) => entry(label).tap();
}
