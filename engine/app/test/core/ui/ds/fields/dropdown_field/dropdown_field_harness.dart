import 'dart:ui' show Tristate;

import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsDropdownField`: a short list in the frame of a field; the open list
/// lives in the overlay of the field ([DsDropdownField.listKey]).
class DsDropdownHarness extends Harness with DecoratedField {
  DsDropdownHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsDropdownHarness>(
    'список',
    _isDropdown,
    DsDropdownHarness.new,
  );

  static bool _isDropdown(Widget w) => w is DsDropdownField;

  Semantics? get _semantics {
    for (final d in descendantsOf(element)) {
      final w = d.widget;
      if (w is Semantics && w.properties.button == true) return w;
    }
    return null;
  }

  String? get label => _semantics?.properties.label;

  /// The variant shown (`''` when none).
  String get value => _semantics?.properties.value ?? '';

  /// The colour the shown variant is drawn in.
  Color? get valueInk => tester
      .renderObject<RenderParagraph>(inside(find.text(value)).first)
      .text
      .style
      ?.color;

  @override
  String get text => value;

  @override
  bool get isEnabled => exists && (_semantics?.properties.enabled ?? false);

  /// Whether the list is open.
  bool get isOpen => keyed(DsDropdownField.listKey).evaluate().isNotEmpty;

  /// The labels of the options (`—` for the empty one).
  List<String> get options {
    final items = widgetAs<DsDropdownField<Object?>>().items;
    return [
      for (final i in items)
        if (i.child case final Text t) t.data ?? '' else '?',
    ];
  }

  /// The width of the open list (`0` when it is closed).
  double get listWidth {
    final list = keyed(DsDropdownField.listKey);
    if (list.evaluate().isEmpty) return 0;
    return tester.getSize(list.first).width;
  }

  /// The variants of the open list, as rendered (without the explanation
  /// at its bottom, [optionHint]).
  List<String> get shownOptions {
    final list = keyed(DsDropdownField.listKey);
    if (list.evaluate().isEmpty) return const [];
    final hint = optionHint;
    return [
      for (final t in textsUnder(list.evaluate().first))
        if (hint.isEmpty || t != hint) t,
    ];
  }

  /// What the semantics tree says about each option of the open list (for a
  /// screen reader or the web with semantics on): its label, and its
  /// explanation as the tooltip (`''` if it has none).
  List<({String label, String tooltip})> get optionSemantics {
    final list = keyed(DsDropdownField.listKey);
    if (list.evaluate().isEmpty) return const [];
    final out = <({String label, String tooltip})>[];
    for (final e in descendantsOf(list.evaluate().first)) {
      final w = e.widget;
      if (w is! Semantics || w.properties.button != true) continue;
      final node = tester.getSemantics(find.byElementPredicate((x) => x == e));
      out.add((label: node.label, tooltip: node.tooltip));
    }
    return out;
  }

  /// What the semantics tree says about the selection of each option of the
  /// open list, by its identifier `option:<value>`: `true` for the chosen one,
  /// `false` for another, `null` if the node says nothing about selection (the
  /// web shows no `aria-selected` / `aria-current` for it).
  Map<String, bool?> get optionChoice {
    final list = keyed(DsDropdownField.listKey);
    if (list.evaluate().isEmpty) return const {};
    final out = <String, bool?>{};
    for (final e in descendantsOf(list.evaluate().first)) {
      final w = e.widget;
      if (w is! Semantics || w.properties.identifier == null) continue;
      final data = tester
          .getSemantics(find.byElementPredicate((x) => x == e))
          .getSemanticsData();
      out[w.properties.identifier!] = switch (data.flagsCollection.isSelected) {
        Tristate.isTrue => true,
        Tristate.isFalse => false,
        Tristate.none => null,
      };
    }
    return out;
  }

  /// The explanation of the variant under the cursor at the bottom of the
  /// open list (`''` when the list is closed or its variants have none).
  String get optionHint {
    final hint = keyed(DsDropdownField.hintKey);
    if (hint.evaluate().isEmpty) return '';
    return textsUnder(hint.evaluate().first).join(' ');
  }

  /// The row of the open list painted in the list selection colour
  /// (`GridStyle.selectionColor`), that is the option under the ↑ ↓ cursor, and
  /// whether it is wholly visible inside the list; `null` if no row has that
  /// colour.
  ({String label, bool whole})? get cursorRow {
    final list = keyed(DsDropdownField.listKey);
    if (list.evaluate().isEmpty) return null;
    final listElement = list.evaluate().first;
    final cursor = GridStyle.of(listElement).selectionColor(focused: true);
    final viewport = find.descendant(
      of: list,
      matching: find.byType(Scrollable),
    );
    final box = tester.getRect(viewport.first);
    for (final e in descendantsOf(listElement)) {
      final w = e.widget;
      if (w is! Container || w.color != cursor) continue;
      final rect = tester.getRect(find.byElementPredicate((x) => x == e));
      return (
        label: textsUnder(e).join(' '),
        whole: rect.top >= box.top - 0.5 && rect.bottom <= box.bottom + 0.5,
      );
    }
    return null;
  }

  /// The list selection colour in the theme of the open list.
  Color? get cursorColor {
    final list = keyed(DsDropdownField.listKey);
    if (list.evaluate().isEmpty) return null;
    return GridStyle.of(list.evaluate().first).selectionColor(focused: true);
  }

  /// Moves a mouse over the middle of the open list and leaves it there
  /// (removed when the test ends).
  Future<void> restMouseOnList() async {
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(
      location: tester.getCenter(keyed(DsDropdownField.listKey)),
    );
    await settle();
  }

  /// The colour of the open list under its rows.
  Color? get listBackground {
    final list = keyed(DsDropdownField.listKey);
    if (list.evaluate().isEmpty) return null;
    return tester
        .widget<Material>(
          find.descendant(of: list, matching: find.byType(Material)).first,
        )
        .color;
  }

  /// Opens (or closes) the list with a click.
  Future<void> open() async {
    await tester.tap(inside(find.byType(InputDecorator)).first);
    await settle();
  }

  /// The field's node in the semantics tree (the test turns the tree on with
  /// `tester.ensureSemantics()`): what a screen reader and the web engine with
  /// semantics see, such as whether it is focusable and focused.
  SemanticsNode get semanticsNode => tester.getSemantics(root);

  /// Performs the semantics tree's focus action on the field, which the web
  /// engine sends when DOM focus reaches its node (from a screen reader or a
  /// Playwright harness).
  Future<void> focusBySemantics() async {
    final node = semanticsNode;
    node.owner!.performAction(node.id, SemanticsAction.focus);
    await settle();
  }

  /// The variant [label] of the open list.
  Finder _option(String label) {
    final option = find.descendant(
      of: keyed(DsDropdownField.listKey),
      matching: find.text(label),
    );
    if (option.evaluate().isEmpty) {
      throw HarnessFailure(
        '$description: немає варіанта «$label». Є: ${shortList(shownOptions)}.',
      );
    }
    return option.first;
  }

  /// A finger taps the option [label] of the open list (the app switches to
  /// touch mode, [HarnessFinger]).
  Future<void> touchOption(String label) async {
    final option = _option(label);
    await HarnessFinger.press(() => tester.tap(option));
    await settle();
  }

  /// A finger long-presses the option [label] of the open list.
  Future<void> touchAndHoldOption(String label) async {
    final option = _option(label);
    await HarnessFinger.press(() => tester.longPress(option));
    await settle();
  }

  /// The mouse clicks the variant [label] of the open list.
  Future<void> clickOption(String label) async {
    final at = tester.getCenter(_option(label));
    final mouse = await HarnessMouse.of(tester);
    await mouse.moveTo(at);
    await mouse.down(at);
    await tester.pump(const Duration(milliseconds: 80));
    await mouse.up();
    await settle();
  }

  /// Chooses [label]: opens the list when it is closed and clicks the
  /// variant.
  Future<void> choose(String label) async {
    if (!isOpen) await open();
    final option = find.descendant(
      of: keyed(DsDropdownField.listKey),
      matching: find.text(label),
    );
    if (option.evaluate().isEmpty) {
      throw HarnessFailure(
        '$description: немає варіанта «$label». Є: ${shortList(shownOptions)}.',
      );
    }
    await tester.tap(option.first);
    await settle();
  }
}
