import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/theme_picker/theme_picker.dart';

import '../../../harness_core/harness.dart';

/// Harness of `ThemePicker`, the settings field (`pref-theme`): what it shows
/// and the list it opens.
class ThemePickerHarness extends Harness {
  ThemePickerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ThemePickerHarness>(
    'вибір теми',
    _isPicker,
    ThemePickerHarness.new,
  );

  static bool _isPicker(Widget w) => w is ThemePicker;

  /// The name of the current theme in the field.
  String get selectedLabel => text;

  /// The tooltip («Тема»).
  String? get tooltip =>
      switch (inside(find.byType(Tooltip)).evaluate().firstOrNull?.widget) {
        final Tooltip t => t.message,
        _ => null,
      };

  /// The accent colour of the theme the application is currently drawn in.
  Color get accent => Theme.of(element).colorScheme.primary;

  /// The box of the field that opens the list.
  WidgetHarness get _opener => child(
    WidgetHarness.kind,
    inside(find.byWidgetPredicate((w) => w is PopupMenuButton)),
    'кнопка списку',
  );

  /// Opens the list with a click.
  Future<ThemeListHarness> open() async {
    await _opener.tap();
    return ThemeListHarness(tester);
  }

  /// Opens the list and chooses the theme [label].
  Future<void> select(String label) async {
    final list = await open();
    await list.choose(label);
  }
}

/// The list of themes on screen: the menu under the field, or the «⋮ → Тема»
/// window (a bottom sheet on a phone).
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
      if (e.hasIcon(Icons.check)) _nameOf(e),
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

  static String _nameOf(WidgetHarness e) => e.has(BrandWordmarkHarness.kind)
      ? e.first(BrandWordmarkHarness.kind).label
      : e.text;

  /// Whether the list is open.
  bool get isOpen => count(_entry) > 0;

  /// The entry of the theme [label].
  WidgetHarness entry(String label) =>
      where(_entry, (e) => _nameOf(e) == label, what: '«$label»');

  /// Chooses the theme [label] with a click.
  Future<void> choose(String label) => entry(label).tap();
}
