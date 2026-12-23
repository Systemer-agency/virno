import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/lazy_column/lazy_column.dart';

import '../../../harness_core/harness.dart';

/// `LazyColumn`: the items it has built, its height, and the scroll above
/// it.
class LazyColumnHarness extends Harness {
  LazyColumnHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<LazyColumnHarness>(
    'ліниві рядки',
    _isLazy,
    LazyColumnHarness.new,
  );

  static bool _isLazy(Widget w) => w is LazyColumn;

  LazyColumnState get _state => stateAs<LazyColumnState>();

  /// The indexes of the items built now.
  List<int> get built => _state.built.toList();

  /// The item [index] when it is built.
  WidgetHarness item(int index) => child(
    WidgetHarness.kind,
    find.descendant(
      of: root,
      matching: find.byWidgetPredicate(
        (w) => w is IndexedSemantics && w.index == index,
        description: 'рядок №${index + 1}',
      ),
    ),
    '№${index + 1}',
  );

  /// The top of item [index] in the column as currently laid out.
  double topOf(int index) => _state.topOf(index);

  /// Scrolls the scroll above the column by [dy] logical pixels (down for
  /// a positive one), as a drag of a finger does.
  Future<void> scrollBy(double dy) async {
    final scrollable = find
        .ancestor(of: root, matching: find.byType(Scrollable))
        .first;
    final state = tester.state<ScrollableState>(scrollable);
    state.position.jumpTo(state.position.pixels + dy);
    await settle();
  }
}
