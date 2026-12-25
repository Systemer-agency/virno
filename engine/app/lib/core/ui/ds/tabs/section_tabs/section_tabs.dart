import 'package:material_ui/material_ui.dart';

import '../app_tab_bar/app_tab_bar.dart';

/// Tabs of a page or a section with their content: the strip on top, the
/// current tab's [children] entry filling the rest. Owns its
/// [AppTabController].
class SectionTabs extends StatelessWidget {
  const SectionTabs({
    super.key,
    required this.tabs,
    required this.children,
    this.initialIndex = 0,
    this.trailing = const [],
  }) : assert(tabs.length == children.length);

  final List<AppTab> tabs;
  final List<Widget> children;
  final int initialIndex;

  /// Widgets at the right end of the strip (a date field).
  final List<Widget> trailing;

  @override
  Widget build(BuildContext context) => AppTabController(
    length: tabs.length,
    initialIndex: initialIndex.clamp(0, tabs.isEmpty ? 0 : tabs.length - 1),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        AppTabBar.page(tabs: tabs, trailing: trailing),
        Expanded(child: AppTabView(children: children)),
      ],
    ),
  );
}
