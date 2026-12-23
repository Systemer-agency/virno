import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsDataSwitcher`: the place where the data replace their placeholder.
class DsDataSwitcherHarness extends Harness {
  DsDataSwitcherHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsDataSwitcherHarness>(
    'зміна заглушки даними',
    _isSwitcher,
    DsDataSwitcherHarness.new,
  );

  static bool _isSwitcher(Widget w) => w is DsDataSwitcher;

  /// What it shows now.
  Object get state => widgetAs<DsDataSwitcher>().state;

  /// How many children carry [key] now.
  int countOf(Key key) => keyed(key).evaluate().length;

  /// The size of the child with [key].
  Size sizeOf(Key key) => tester.getSize(keyed(key));

  /// The state of the widget with [key] (to tell whether the element is the
  /// same).
  State stateOf(Key key) => tester.state(keyed(key));
}
