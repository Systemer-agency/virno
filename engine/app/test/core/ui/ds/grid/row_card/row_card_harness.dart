import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `RowCard`, a grid row as a card, collapsed or expanded. Gestures are
/// the inherited `touch()`, `touchAndHold()`, `tap()` and `doubleTap()` on the
/// card.
class RowCardHarness extends Harness {
  RowCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RowCardHarness>(
    'картка рядка',
    _isCard,
    RowCardHarness.new,
  );

  static bool _isCard(Widget w) => w is RowCard;

  RowCard get _card => widgetAs<RowCard>();

  RowCardContent get _content => _card.content;

  /// The title as shown (its parts joined by « · »).
  String get title => _content.titleText;

  /// The amount on the right; `''` if none (also in an expanded card, which
  /// does not show it).
  String get amount => _card.expanded ? '' : _content.amountText;

  /// The second line; `''` in an expanded card.
  String get detail => _card.expanded ? '' : _content.detailText;

  /// The row number shown on the left; `null` if none.
  int? get number => _card.spec.rowNumber ? _card.number : null;

  bool get isExpanded => _card.expanded;
  bool get isSelected => _card.selected;
  bool get hasError => _card.error;
  bool get hasStatus => _card.status != null;

  /// The column labels of the title, the amount and the second line: where the
  /// `RowCardSpec` rule put each.
  ({List<String> title, String? amount, List<String> detail}) get places {
    final spec = _card.spec;
    String label(int i) => spec.columns[i].label;
    return (
      title: [for (final i in spec.title) label(i)],
      amount: spec.amount == null ? null : label(spec.amount!),
      detail: [for (final i in spec.detail) label(i)],
    );
  }

  /// The ids of the row commands (`RowCardAction.id`) shown in the header of
  /// the expanded card.
  List<String> get actions =>
      _card.expanded ? [for (final a in _card.actions) a.id] : const [];

  /// The button of the command [id] in the header of the expanded card.
  ToolbarIconButtonHarness action(String id) =>
      byKey(ToolbarIconButtonHarness.kind, Key(id));

  /// The rectangle of the part that shows the text [text] (the title, the
  /// amount, a part of the second line), in the window.
  Rect rectOfText(String text) {
    final found = inside(find.text(text));
    if (found.evaluate().isEmpty) {
      throw HarnessFailure(
        '$description: немає тексту «$text». Є: ${shortList(texts)}.',
      );
    }
    return tester.getRect(found.first);
  }
}

/// Drives `GridLayoutToggle`, a grid's «Таблиця / Картки» switch: one icon
/// button that shows the other layout.
class GridLayoutToggleHarness extends Harness {
  GridLayoutToggleHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<GridLayoutToggleHarness>(
    'перемикач «Таблиця / Картки»',
    _isToggle,
    GridLayoutToggleHarness.new,
  );

  static bool _isToggle(Widget w) => w is GridLayoutToggle;

  /// The button itself.
  ButtonHarness get button => first(ButtonHarness.kind);

  /// The button's tooltip, which is its name: «Показати картками» over a table,
  /// «Показати таблицею» over the cards.
  String? get tooltip => button.tooltip;

  /// «Таблиця» or «Картки»: the layout shown (the button offers the other).
  String get shown => tooltip == GridLayoutToggle.tooltips[GridLayout.cards]
      ? GridLayoutToggle.labels[GridLayout.table]!
      : GridLayoutToggle.labels[GridLayout.cards]!;

  /// Shows the table with the mouse (does nothing if it is already shown).
  Future<void> table() => _show(GridLayout.table, finger: false);

  /// Shows the cards with the mouse (does nothing if they are already shown).
  Future<void> cards() => _show(GridLayout.cards, finger: false);

  /// Shows the table with a finger.
  Future<void> touchTable() => _show(GridLayout.table, finger: true);

  /// Shows the cards with a finger.
  Future<void> touchCards() => _show(GridLayout.cards, finger: true);

  /// The button is brought into view first: under the cards of a phone
  /// form it may be below the screen.
  Future<void> _show(GridLayout layout, {required bool finger}) async {
    if (shown == GridLayoutToggle.labels[layout]) return;
    await button.ensureVisible();
    await (finger ? button.touch() : button.tap());
  }
}
