// Drives the «Усе в розділі» index of a section's workplace.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/sections/section_page/section_index/section_index.dart';

import '../../../../harness_core/harness.dart';

class SectionIndexHarness extends Harness {
  SectionIndexHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SectionIndexHarness>(
    'покажчик «Усе в розділі»',
    _isIndex,
    SectionIndexHarness.new,
  );

  static bool _isIndex(Widget w) => w is SectionIndex;

  /// The entry [code] of kind [itemKind] (`document`, `report`, …): key
  /// `section-item-<kind>-<code>`.
  WidgetHarness item(String itemKind, String code) =>
      byKey(WidgetHarness.kind, Key('section-item-$itemKind-$code'));

  /// The group [code] (key `section-group-<code>`).
  WidgetHarness group(String code) =>
      byKey(WidgetHarness.kind, Key('section-group-$code'));

  /// The group names, in order.
  List<String> get groupLabels => [
    for (final t in all(SectionTitleHarness.kind))
      if (t.isMinor) t.text,
  ];

  /// The `section-item-<kind>-<code>` keys of the entries, in order.
  List<String> get itemKeys => [
    for (final w in all(WidgetHarness.ofType<InkWell>()))
      if (w.widgetAs<InkWell>().key case ValueKey<String>(:final value)
          when value.startsWith('section-item-'))
        value,
  ];

  /// The row of the group [code] a finger unfolds on a phone (key
  /// `section-group-toggle-<code>`).
  WidgetHarness groupToggle(String code) =>
      byKey(WidgetHarness.kind, Key('section-group-toggle-$code'));

  /// The number of group columns side by side (depends on the width alone).
  int get columns => widgetAs<SectionIndex>().columns;

  /// Whether the index folds its groups (a phone).
  bool get isAccordion => widgetAs<SectionIndex>().accordion;

  /// The codes of the groups that are currently unfolded.
  List<String> get openGroups => [
    for (final g in widgetAs<SectionIndex>().section.groups)
      if (_isOpen(g.code)) g.code,
  ];

  bool _isOpen(String code) => all(WidgetHarness.ofType<Semantics>()).any(
    (s) =>
        s.widgetAs<Semantics>().properties.expanded == true &&
        s.widgetAs<Semantics>().child is InkWell &&
        (s.widgetAs<Semantics>().child! as InkWell).key ==
            Key('section-group-toggle-$code'),
  );

  /// Makes the entry [code] of kind [itemKind] reachable: on a phone
  /// unfolds its group, as a finger would, then scrolls it into view.
  Future<void> reveal(String itemKind, String code) async {
    final entry = item(itemKind, code);
    if (isAccordion) {
      for (final g in widgetAs<SectionIndex>().section.groups) {
        if (!g.items.any((i) => i.kind.name == itemKind && i.code == code)) {
          continue;
        }
        if (!_isOpen(g.code)) {
          await groupToggle(g.code).ensureVisible();
          await groupToggle(g.code).tap();
        }
      }
    }
    await entry.ensureVisible();
  }

  /// «+» of the journal [code].
  ToolbarIconButtonHarness create(String code) =>
      byKey(ToolbarIconButtonHarness.kind, Key('section-create-$code'));

  /// The star of the report [code].
  ToolbarIconButtonHarness star(String code) =>
      byKey(ToolbarIconButtonHarness.kind, Key('section-fav-$code'));

  /// The key `section-item-…` of the entry that has the keyboard.
  String? get focusedItem {
    for (final w in all(WidgetHarness.ofType<InkWell>())) {
      if (w.hasFocus) {
        if (w.widgetAs<InkWell>().key case ValueKey<String>(:final value)) {
          return value;
        }
      }
    }
    return null;
  }
}
