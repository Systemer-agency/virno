import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/ds/fields/field_border.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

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

/// A strip between two fields (for the focus order).
class AppTabBarHost extends StatelessWidget {
  const AppTabBarHost({super.key});

  @override
  Widget build(BuildContext context) =>
      const AppTabController(length: 3, child: AppTabBar(tabs: _three));
}

void main() {
  group('under the mouse (quiet, a tab a light '
      'fill)', () {
    testWidgets('a tab not current: a light fill (≤ 6 %) and a darker label; '
        'the current one does not change', (tester) async {
      await _pump(tester, const AppTabBarHost());
      final strip = ScreenHarness(tester).first(AppTabBarHarness.kind);
      final scheme = AppTheme.of().colorScheme;
      // The current tab first, while the mouse is over no tab.
      final current = strip.tab('Перша');
      final shown = strip.labelColorOf('Перша');
      final still = current.inkFills;
      await current.hover();
      expect(current.inkFills, still, reason: 'the current tab');
      expect(strip.labelColorOf('Перша'), shown);

      final other = strip.tab('Друга');
      final calm = strip.labelColorOf('Друга');
      final before = other.inkFills;
      await other.hover();
      final added = [
        for (final f in other.inkFills)
          if (!before.contains(f)) f,
      ];
      expect(added, isNotEmpty, reason: 'a light fill under the mouse');
      for (final f in added) {
        expect(f.color.a, lessThanOrEqualTo(0.06), reason: '$f');
      }
      expect(strip.labelColorOf('Друга'), scheme.onSurface);
      expect(calm, isNot(scheme.onSurface));
      // Once the mouse has moved to the current tab, the other tab looks as
      // before.
      await current.hover();
      expect(strip.labelColorOf('Друга'), calm);
      expect(current.inkFills, still);
    });

    testWidgets('a press on a tab makes no wave and adds no fill to the '
        'light one of the mouse', (tester) async {
      await _pump(tester, const AppTabBarHost());
      final strip = ScreenHarness(tester).first(AppTabBarHarness.kind);
      final other = strip.tab('Третя');
      final before = other.inkFills;
      final pressed = await other.readWhilePressed(() => other.inkFills);
      expect(pressed.where((f) => f.shape == 'circle'), isEmpty);
      for (final f in pressed.where((f) => !before.contains(f))) {
        expect(f.color.a, lessThanOrEqualTo(0.06), reason: '$f');
      }
    });
  });

  group('tabs', () {
    testWidgets('Ctrl+PgDn / Ctrl+PgUp switch tabs from the content', (
      tester,
    ) async {
      await _pump(
        tester,
        SectionTabs(
          tabs: _three,
          children: [
            const TextField(key: Key('field')),
            for (final i in [1, 2]) Text('Зміст $i'),
          ],
        ),
      );
      final screen = ScreenHarness(tester);
      final field = screen.byKey(TextFieldHarness.kind, const Key('field'));
      await field.tap();
      await screen.keys.nextTab();
      expect(screen, showsText('Зміст 1'));

      // The strip itself: ← / → / Home / End and Ctrl+PgUp.
      final strip = screen.first(AppTabBarHarness.kind);
      expect(strip.labels, hasLength(3));
      await screen.box(const Key('t1')).tap();
      // With no focus on the page, Tab reaches the strip.
      final focus = FocusManager.instance;
      focus.primaryFocus?.unfocus();
      await tester.pump();
      await screen.keys.send(LogicalKeyboardKey.tab);
      await tester.pump();
      await screen.keys.arrowRight();
      expect(screen, showsText('Зміст 2'));
      await screen.keys.home();
      expect(field, isShown);
      await screen.keys.end();
      expect(screen, showsText('Зміст 2'));
      await screen.keys.previousTab();
      expect(screen, showsText('Зміст 1'));
    });

    testWidgets('the strip is one Tab stop', (tester) async {
      await _pump(
        tester,
        Column(
          children: [
            const TextField(key: Key('before')),
            const SizedBox(height: 40, child: AppTabBarHost()),
            const TextField(key: Key('after')),
          ],
        ),
      );
      final screen = ScreenHarness(tester);
      await screen.byKey(TextFieldHarness.kind, const Key('before')).tap();
      await screen.keys.send(LogicalKeyboardKey.tab);
      await tester.pump();
      await screen.keys.send(LogicalKeyboardKey.tab);
      await tester.pump();
      expect(
        screen.byKey(TextFieldHarness.kind, const Key('after')).hasFocus,
        isTrue,
        reason: 'focused: ${screen.focusedDescription}',
      );
    });

    testWidgets('a controlled strip reports the choice and may show none', (
      tester,
    ) async {
      int? chosen;
      int? selected;
      await _pump(
        tester,
        StatefulBuilder(
          builder: (context, setState) => TabKeys.controlled(
            count: 3,
            selected: selected,
            onSelected: (i) => setState(() => selected = chosen = i),
            child: Column(
              children: [
                AppTabBar(
                  tabs: _three,
                  selected: selected,
                  onSelected: (i) => setState(() => selected = chosen = i),
                ),
                const TextField(key: Key('content')),
              ],
            ),
          ),
        ),
      );
      // No tab is current: the indicator is not drawn.
      final screen = ScreenHarness(tester);
      TabBar bar() => screen.firstOfType<TabBar>().widgetAs<TabBar>();
      expect(bar().indicator, const BoxDecoration());

      await screen.box(const Key('t2')).tap();
      expect(chosen, 2);
      // A click on a tab moves the keyboard to the strip: ← / → continue from
      // there, and the keys of the surrounding form (Ins of a table area) reach
      // it.
      final strip = screen.first(AppTabBarHarness.kind);
      expect(strip.hasFocus, isTrue);
      await screen.keys.arrowLeft();
      expect(chosen, 1);

      await screen.byKey(TextFieldHarness.kind, const Key('content')).tap();
      await screen.keys.previousTab();
      expect(chosen, 0);
      expect(bar().controller!.index, 0);
    });
  });

  testWidgets('the current tab is a tile, with the mark of the current thing '
      'in a theme of lines; with the keyboard on the strip a line of ink goes '
      'round it', (tester) async {
    await _pump(
      tester,
      const AppTabController(
        length: 2,
        child: AppTabBar(tabs: [AppTab('Усі'), AppTab('Друга')]),
      ),
    );
    final bar = ScreenHarness(tester).firstOfType<TabBar>().widgetAs<TabBar>();
    final scheme = AppTheme.of().colorScheme;
    TabTileDecoration look({bool mark = true, bool focused = false}) =>
        TabTileDecoration(
          fill: scheme.secondaryContainer,
          ink: scheme.onSurface,
          radius: DsShape.virno.radiusControl,
          mark: mark,
          focused: focused,
        );
    expect(bar.indicator, look(mark: false));
    expect(look().hashCode, look().hashCode);
    expect(look(), isNot(look(focused: true)));
    expect(look(), isNot(look(mark: false)));
    void paint(Canvas canvas, Decoration of) => of.createBoxPainter().paint(
      canvas,
      Offset.zero,
      const ImageConfiguration(size: Size(80, AppTabBar.height)),
    );
    final tile = RRect.fromRectAndRadius(
      const Rect.fromLTRB(
        0,
        TabTileDecoration.inset,
        80,
        AppTabBar.height - TabTileDecoration.inset,
      ),
      Radius.circular(DsShape.virno.radiusControl),
    );
    final mark = DsFieldMark.at(tile.outerRect, inset: DsSpace.md);
    expect(
      (Canvas canvas) => paint(canvas, look(mark: false)),
      paintsExactlyCountTimes(#drawRRect, 1),
    );
    expect(
      (Canvas canvas) => paint(canvas, look()),
      paints
        ..rrect(rrect: tile, color: scheme.secondaryContainer)
        ..rrect(rrect: mark, color: scheme.onSurface),
    );
    expect(
      (Canvas canvas) => paint(canvas, look(focused: true)),
      paints
        ..rrect(rrect: tile, color: scheme.secondaryContainer)
        ..rrect(strokeWidth: DsLine.block, color: scheme.onSurface)
        ..rrect(rrect: mark, color: scheme.onSurface),
    );
  });

  testWidgets('AppTabView: no swipe; Ctrl+PgDn from the page switches', (
    tester,
  ) async {
    await _pump(
      tester,
      AppTabController(
        length: 3,
        child: Column(
          children: [
            const AppTabBar(tabs: _three),
            Expanded(
              child: AppTabView(
                children: [
                  const TextField(key: Key('field')),
                  for (final i in [1, 2]) Text('Сторінка $i'),
                ],
              ),
            ),
          ],
        ),
      ),
    );
    final screen = ScreenHarness(tester);
    final view = screen.first(AppTabViewHarness.kind);
    expect(view.pageCount, 3);
    expect(view.swipeDisabled, isTrue);
    expect(view.keysScope.isControlled, isFalse);
    await screen.byKey(TextFieldHarness.kind, const Key('field')).tap();
    await screen.keys.nextTab();
    expect(screen.first(AppTabBarHarness.kind).selectedLabel, 'Друга');
    expect(screen, showsText('Сторінка 1'));
  });

  testWidgets('a controlled strip drives TabKeys.controlled', (tester) async {
    var selected = 0;
    await _pump(
      tester,
      StatefulBuilder(
        builder: (context, setState) => TabKeys.controlled(
          count: 3,
          selected: selected,
          onSelected: (i) => setState(() => selected = i),
          child: Column(
            children: [
              AppTabBar(
                tabs: _three,
                selected: selected,
                onSelected: (i) => setState(() => selected = i),
              ),
              const TextField(key: Key('field')),
            ],
          ),
        ),
      ),
    );
    final screen = ScreenHarness(tester);
    expect(screen.first(TabKeysHarness.kind).isControlled, isTrue);
    await screen.byKey(TextFieldHarness.kind, const Key('field')).tap();
    await screen.keys.nextTab();
    expect(selected, 1);
  });

  group('tabs that do not fit (KB2: «Налаштування» at 1280 px)', () {
    const eight = [
      AppTab('База даних', key: Key('t0')),
      AppTab('Період і облікова політика', key: Key('t1')),
      AppTab('Норми законодавства', key: Key('t2')),
      AppTab('Налаштування програми', key: Key('t3')),
      AppTab('Курси валют', key: Key('t4')),
      AppTab('Інтерфейс', key: Key('t5')),
      AppTab('Мережевий доступ', key: Key('t6')),
      AppTab('Повідомлення про проблему', key: Key('t7')),
    ];

    Future<ScreenHarness> pumpStrip(
      WidgetTester tester,
      double width, {
      bool inputMode = false,
    }) async {
      Widget strip(Widget child) =>
          inputMode ? InputModeScope(child: child) : child;
      await _pump(
        tester,
        strip(
          Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: width,
              height: 300,
              child: SectionTabs(
                tabs: eight,
                children: [
                  for (final t in eight)
                    TextField(key: ValueKey('field ${t.label}')),
                ],
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      return ScreenHarness(tester);
    }

    testWidgets('a finger: «Усі вкладки» names no keys and opens by a touch', (
      tester,
    ) async {
      final screen = await pumpStrip(tester, 600, inputMode: true);
      final strip = screen.first(AppTabBarHarness.kind);
      await strip.tab('Період і облікова політика').touch();
      expect(strip.selectedLabel, 'Період і облікова політика');
      expect(strip.hasTooltip(AppTabBar.moreLabel), isTrue);
      expect(strip.hasTooltip(AppTabBar.moreTooltip), isFalse);
      await strip.moreButton.touch();
      expect(screen.arrowMenu.currentText, 'Період і облікова політика');
    });

    testWidgets('a strip that fits has no «Усі вкладки»', (tester) async {
      await _pump(tester, const AppTabBarHost());
      await tester.pumpAndSettle();
      final screen = ScreenHarness(tester);
      expect(screen.first(AppTabBarHarness.kind).hasMore, isFalse);
    });

    testWidgets('a narrow strip: «Усі вкладки» lists every tab, opens on the '
        'current one, ↓ Enter goes to the next; the tab shown is in view', (
      tester,
    ) async {
      final screen = await pumpStrip(tester, 600);
      var strip = screen.first(AppTabBarHarness.kind);
      expect(strip.hasMore, isTrue);
      expect(strip.hasTooltip(AppTabBar.moreTooltip), isTrue);
      expect(strip.isTabSeen(7), isFalse, reason: 'the last tab is off');

      var menu = await strip.openMore();
      expect(menu.labels, [for (final t in eight) t.label]);
      expect(screen.arrowMenu.currentText, 'База даних');
      expect(screen.arrowMenu.hasFocusOnCurrent, isTrue);
      await menu.keys.arrowDown();
      await menu.keys.enter();
      await tester.pumpAndSettle();
      expect(strip.selectedLabel, 'Період і облікова політика');

      menu = await strip.openMore();
      expect(screen.arrowMenu.currentText, 'Період і облікова політика');
      for (var i = 0; i < 6; i++) {
        await menu.keys.arrowDown();
      }
      await menu.keys.enter();
      await tester.pumpAndSettle();
      strip = screen.first(AppTabBarHarness.kind);
      expect(strip.selectedLabel, 'Повідомлення про проблему');
      expect(strip.isTabSeen(7), isTrue, reason: 'scrolled into view');
      expect(strip.hasFocus, isTrue, reason: 'the keys of the strip go on');

      // The strip's keys reach every tab and scroll each into view.
      await screen.keys.home();
      await tester.pumpAndSettle();
      expect(strip.selectedIndex, 0);
      expect(strip.isTabSeen(0), isTrue);
      for (var i = 1; i < eight.length; i++) {
        await screen.keys.arrowRight();
        await tester.pumpAndSettle();
        expect(strip.isTabSeen(i), isTrue, reason: '«${eight[i].label}»');
      }
    });

    testWidgets('«Усі вкладки» is not a Tab stop: Tab goes from the strip '
        'into the tab', (tester) async {
      final screen = await pumpStrip(tester, 600);
      final strip = screen.first(AppTabBarHarness.kind);
      await strip.select('База даних');
      await screen.keys.send(LogicalKeyboardKey.tab);
      await tester.pump();
      expect(
        screen
            .byKey(TextFieldHarness.kind, const ValueKey('field База даних'))
            .hasFocus,
        isTrue,
        reason: 'focused: ${screen.focusedDescription}',
      );
    });
  });

  group('one motion of the tabs', () {
    Widget view({bool reduced = false}) => MediaQuery(
      data: MediaQueryData(
        size: const Size(1280, 700),
        disableAnimations: reduced,
      ),
      child: AppTabController(
        length: 3,
        child: Column(
          children: [
            const AppTabBar(tabs: _three),
            Expanded(
              child: AppTabView(
                children: [
                  const TextField(key: Key('first')),
                  const TextField(key: Key('second')),
                  const Text('Третя сторінка'),
                ],
              ),
            ),
          ],
        ),
      ),
    );

    testWidgets('the content of the next tab is there from the first frame, '
        'in its place; only the tile of the tab moves, for DsDuration.tab', (
      tester,
    ) async {
      await _pump(tester, view());
      final screen = ScreenHarness(tester);
      final tabs = screen.first(AppTabControllerHarness.kind);
      final content = screen.first(AppTabViewHarness.kind).motion;
      expect(tabs.duration, DsDuration.tab);
      expect(content.opacity, 1);
      final place = content.rect;
      await screen.byKey(TextFieldHarness.kind, const Key('first')).tap();

      HarnessSettle.oneFrame();
      await screen.keys.nextTab();
      // The new tab is there immediately and its field already has the
      // keyboard: the keys do not wait for the motion.
      await tester.pump();
      final second = screen.byKey(TextFieldHarness.kind, const Key('second'));
      expect(second, isShown);
      expect(second.hasFocus, isTrue);
      expect(tabs.index, 1);
      // No fade: since the old content is gone, the first frame of a fade would
      // be an empty page, and the content would blink.
      final field = second.rect;
      expect(content.opacity, 1);
      await tester.pump(DsDuration.tab ~/ 3);
      expect(content.opacity, 1);
      expect(second.rect, field);
      expect(content.rect, place);
      expect(tabs.offset, inExclusiveRange(0, 1));
      await tester.pump(DsDuration.tab);
      expect(second.rect, field);
      expect(tabs.offset, 1);
    });

    testWidgets('keys pressed during the motion are not lost', (tester) async {
      await _pump(tester, view());
      final screen = ScreenHarness(tester);
      final tabs = screen.first(AppTabControllerHarness.kind);
      await screen.byKey(TextFieldHarness.kind, const Key('first')).tap();
      HarnessSettle.oneFrame();
      await screen.keys.nextTab();
      await screen.keys.nextTab();
      expect(tabs.index, 2);
      await tester.pump(DsDuration.tab * 2);
      expect(screen, showsText('Третя сторінка'));
    });

    testWidgets('without the animations of the system the tab changes at '
        'once', (tester) async {
      await _pump(tester, view(reduced: true));
      final screen = ScreenHarness(tester);
      final tabs = screen.first(AppTabControllerHarness.kind);
      final content = screen.first(AppTabViewHarness.kind).motion;
      expect(tabs.duration, Duration.zero);
      await screen.byKey(TextFieldHarness.kind, const Key('first')).tap();
      HarnessSettle.oneFrame();
      await screen.keys.nextTab();
      await tester.pump();
      expect(content.opacity, 1);
      expect(tabs.offset, 1);
    });

    testWidgets('a controlled strip: the content of the page switches at '
        'once', (tester) async {
      var selected = 0;
      await _pump(
        tester,
        StatefulBuilder(
          builder: (context, setState) => Column(
            children: [
              AppTabBar(
                tabs: _three,
                selected: selected,
                onSelected: (i) => setState(() => selected = i),
              ),
              Expanded(
                child: AppTabSwitch(
                  index: selected,
                  child: Text('Вміст $selected'),
                ),
              ),
            ],
          ),
        ),
      );
      final screen = ScreenHarness(tester);
      final strip = screen.first(AppTabBarHarness.kind);
      final content = screen.first(AppTabSwitchHarness.kind);
      HarnessSettle.oneFrame();
      await strip.select('Третя');
      await tester.pump();
      expect(screen, showsText('Вміст 2'));
      expect(content.index, 2);
      expect(content.opacity, 1);
    });
  });
}
