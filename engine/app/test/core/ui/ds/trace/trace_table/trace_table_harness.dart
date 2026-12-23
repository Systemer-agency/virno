// Drives `DsTraceTable`, the table of a calculation trace (the breakdown of a
// closing step, the tables of an explanation card). It is found by its
// semantics identifier `grid:explanation.<code>`, the locator that Playwright
// and the agents use («Пояснення розрахунку»).
import 'package:material_ui/material_ui.dart';

import '../../../../../harness_core/harness.dart';

/// The semantics identifier a widget declares (`Semantics(identifier:)`).
String? _idOf(Widget w) => w is Semantics ? w.properties.identifier : null;

/// [text] with ordinary spaces in place of the no-break ones the client
/// puts between the groups of digits and before a unit.
String _plain(String text) => text.replaceAll('\u00A0', ' ');

/// A row of a table of a trace (`grid:explanation.<code>/<n>`).
class DsTraceTableRowHarness extends Harness {
  DsTraceTableRowHarness(super.tester, super.root, super.description);

  static final kind = HarnessKind<DsTraceTableRowHarness>(
    'рядок таблиці пояснення',
    (w) => RegExp(r'^grid:explanation\..*/\d+$').hasMatch(_idOf(w) ?? ''),
    DsTraceTableRowHarness.new,
  );

  String get id => _idOf(element.widget) ?? '';

  /// The label of the row's semantics node: its cells, one per line.
  String get semanticsLabel => _plain(tester.getSemantics(root).label);
}

/// `DsTraceTable`: the header, the rows, the totals line; how it scrolls
/// inside its box.
class DsTraceTableHarness extends Harness {
  DsTraceTableHarness(super.tester, super.root, super.description);

  static final kind = HarnessKind<DsTraceTableHarness>(
    'таблиця пояснення',
    (w) => RegExp(r'^grid:explanation\.[^/]*$').hasMatch(_idOf(w) ?? ''),
    DsTraceTableHarness.new,
  );

  String get id => _idOf(element.widget) ?? '';

  /// The labels of the columns.
  List<String> get columns =>
      first(WidgetHarness.ofType<IntrinsicHeight>()).texts;

  /// The rows built now (a table that scrolls builds what is in view).
  List<DsTraceTableRowHarness> get rows => all(DsTraceTableRowHarness.kind);

  /// The texts of the row [index] among the built ones.
  List<String> row(int index) => rows[index].texts.map(_plain).toList();

  /// The totals line; empty when the table has none.
  List<String> get totals {
    final line = byKey(WidgetHarness.kind, ValueKey('$id:totals'));
    return line.exists ? line.texts.map(_plain).toList() : const [];
  }

  SingleChildScrollView? get _sideways {
    for (final s in all(WidgetHarness.ofType<SingleChildScrollView>())) {
      final view = s.widgetAs<SingleChildScrollView>();
      if (view.scrollDirection == Axis.horizontal) return view;
    }
    return null;
  }

  ListView? get _down => switch (maybe(WidgetHarness.ofType<ListView>())) {
    final list? => list.widgetAs<ListView>(),
    null => null,
  };

  /// The table is wider than its box and scrolls sideways inside it.
  bool get scrollsSideways => _sideways != null;

  /// The table has more rows than it shows and scrolls down inside its
  /// box.
  bool get scrollsDown => _down != null;

  /// How far it is scrolled sideways and down.
  double get sidewaysOffset => _sideways?.controller?.offset ?? 0;
  double get downOffset => _down?.controller?.offset ?? 0;

  /// The width of the table itself (all its columns).
  double get contentWidth =>
      first(WidgetHarness.ofType<IntrinsicHeight>()).size.width;

  /// Whether Tab stops on the table (one that scrolls).
  bool get isFocusStop {
    for (final f in all(WidgetHarness.ofType<Focus>())) {
      final focus = f.widgetAs<Focus>();
      if (focus.onKeyEvent != null) return focus.canRequestFocus;
    }
    return false;
  }
}
