import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `SectionTabs`: the strip with the content of the current tab.
class SectionTabsHarness extends Harness {
  SectionTabsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SectionTabsHarness>(
    'вкладки розділу',
    _isSectionTabs,
    SectionTabsHarness.new,
  );

  static bool _isSectionTabs(Widget w) => w is SectionTabs;

  AppTabBarHarness get tabBar => first(AppTabBarHarness.kind);

  List<String> get labels => tabBar.labels;
  String? get selectedLabel => tabBar.selectedLabel;

  Future<void> select(String label) => tabBar.select(label);
}
