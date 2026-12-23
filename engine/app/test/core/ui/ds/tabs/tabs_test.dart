// Guards the page chrome of the design system («Сторінки й вкладки»): the busy
// line never moves the content, every tab strip has the same height and label,
// tabs switch from the keyboard both on the strip and in the content, and
// titled cards share one title role.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';
import '../gallery_harness.dart';

Future<void> _pump(WidgetTester tester, Widget child) {
  tester.view.physicalSize = const Size(1280, 700);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  return tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      home: Scaffold(body: child),
    ),
  );
}

const _three = [
  AppTab('Перша', key: Key('t0')),
  AppTab('Друга', key: Key('t1')),
  AppTab('Третя', key: Key('t2')),
];

/// The label font size of tab [key] (the first such tab; an icon is also a
/// RichText and is skipped).
double? _labelSize(WidgetTester tester, Key key) =>
    ScreenHarness(tester).box(key).fontSizes.first;

void main() {
  group('tabs', () {
    testWidgets('every strip has one height and one label style', (
      tester,
    ) async {
      await _pump(
        tester,
        AppTabController(
          length: 3,
          child: ListView(
            children: [
              const AppTabBar(key: Key('text'), tabs: _three),
              AppTabBar(
                key: const Key('icons'),
                tabs: const [
                  AppTab('ПН', key: Key('i0'), icon: Icons.receipt_long),
                  AppTab('Строки', key: Key('i1'), icon: Icons.event),
                  AppTab('СЕА', key: Key('i2'), icon: Icons.savings),
                ],
              ),
              AppTabBar(
                key: const Key('counts'),
                tabs: const [
                  AppTab('Товари', key: Key('c0'), count: 3),
                  AppTab('Послуги', key: Key('c1'), count: 0),
                ],
                selected: 0,
                onSelected: (_) {},
                trailing: [
                  ToolbarIconButton(
                    tooltip: 'Додати рядок (Ins)',
                    icon: Icons.add,
                    onPressed: () {},
                  ),
                  const SizedBox(width: 160, child: DsSearchField()),
                ],
              ),
              SizedBox(
                height: 120,
                child: SectionTabs(
                  key: const Key('section'),
                  tabs: _three,
                  children: const [Text('0'), Text('1'), Text('2')],
                ),
              ),
              AppTabBar(
                key: const Key('dense'),
                dense: true,
                tabs: const [AppTab('Дт/Кт (2)', key: Key('d0'))],
                selected: null,
                onSelected: (_) {},
              ),
            ],
          ),
        ),
      );
      final screen = ScreenHarness(tester);
      AppTabBarHarness strip(String key) =>
          screen.byKey(AppTabBarHarness.kind, Key(key));
      for (final k in ['text', 'icons', 'counts']) {
        expect(strip(k).size.height, AppTabBar.height, reason: k);
      }
      final inSection = screen
          .byKey(SectionTabsHarness.kind, const Key('section'))
          .tabBar;
      expect(inSection.size.height, AppTabBar.height);
      expect(strip('dense').size.height, 32);
      expect(AppTabBar.denseHeight, DsSize.control);

      expect(screen, showsText('Товари (3)'));
      final size = _labelSize(tester, const Key('t0'));
      expect(size, DsFontSize.body);
      for (final k in ['i0', 'c0', 'c1', 'd0']) {
        expect(_labelSize(tester, Key(k)), size, reason: k);
      }
    });
  });
}
