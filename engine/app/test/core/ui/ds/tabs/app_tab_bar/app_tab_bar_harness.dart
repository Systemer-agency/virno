import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `AppTabBar`: the tab strip (one Tab stop; ← → Home End on it,
/// Ctrl+PgUp / Ctrl+PgDn also from the content).
class AppTabBarHarness extends Harness {
  AppTabBarHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AppTabBarHarness>(
    'смуга вкладок',
    _isTabBar,
    AppTabBarHarness.new,
  );

  static bool _isTabBar(Widget w) => w is AppTabBar;

  AppTabBar get _bar => widgetAs<AppTabBar>();

  /// The tabs as read: «Товари (3)».
  List<String> get labels => [for (final t in _bar.tabs) t.text];

  /// The keys of the tabs (`AppTab.key`).
  List<Key?> get tabKeys => [for (final t in _bar.tabs) t.key];

  /// The tooltips of the tabs (`null` where none).
  List<String?> get tooltips => [for (final t in _bar.tabs) t.tooltip];

  /// The index of the current tab (`null` if none, as in a collapsed panel).
  int? get selectedIndex {
    final b = _bar;
    if (b.onSelected != null) return b.selected;
    // Otherwise takes it from the controller of the enclosing
    // `AppTabController`.
    return AppTabController.maybeOf(element)?.index;
  }

  /// The label of the current tab.
  String? get selectedLabel {
    final i = selectedIndex;
    return i == null || i < 0 || i >= labels.length ? null : labels[i];
  }

  bool get isDense => _bar.dense;

  /// The tab at [index].
  WidgetHarness tabAt(int index) => child(
    WidgetHarness.kind,
    nthOf(inside(find.byType(Tab)), index),
    'вкладка №${index + 1}',
  );

  int _indexOf(String label) {
    final l = labels;
    var i = l.indexOf(label);
    if (i < 0) i = [for (final t in _bar.tabs) t.label].indexOf(label);
    if (i < 0) {
      throw HarnessFailure(
        '$description: немає вкладки «$label». Є: ${shortList(l)}.',
      );
    }
    return i;
  }

  /// The tab [label] (with or without its count: «Товари» or «Товари (3)»).
  WidgetHarness tab(String label) => tabAt(_indexOf(label));

  /// Clicks the tab [label].
  Future<void> select(String label) => tab(label).tap();

  /// The colour the label of the tab [label] is drawn in now (the strip passes
  /// it through the tab's default text style).
  Color? labelColorOf(String label) {
    final text = tab(label).element;
    Color? color;
    void visit(Element e) {
      if (color != null) return;
      if (e.widget case final Text t) {
        color = DefaultTextStyle.of(e).style.merge(t.style).color;
        return;
      }
      e.visitChildElements(visit);
    }

    visit(text);
    return color;
  }

  /// Ctrl+PgDn / Ctrl+PgUp (from the focus, wherever it is in the tabs).
  Future<void> next() => keys.nextTab();
  Future<void> previous() => keys.previousTab();

  /// The part of the window the tabs scroll in (the strip without «Усі
  /// вкладки» and the trailing widgets).
  Rect get tabsArea => tester
      .getRect(inside(find.byType(TabBar)).first)
      .intersect(tester.getRect(inside(find.byType(Scrollable)).first));

  /// Whether the tab at [index] is seen whole on the strip.
  bool isTabSeen(int index) {
    final area = tabsArea;
    final r = tabAt(index).rect;
    return r.left >= area.left - 0.5 && r.right <= area.right + 0.5;
  }

  /// «Усі вкладки»: shown while the tabs do not fit.
  WidgetHarness get moreButton => byKey(WidgetHarness.kind, AppTabBar.moreKey);

  bool get hasMore => keyed(AppTabBar.moreKey).evaluate().isNotEmpty;

  /// Opens «Усі вкладки» (the menu is in the overlay).
  Future<MenuHarness> openMore() async {
    await moreButton.tap();
    return MenuHarness(tester);
  }
}

/// `TabKeys`: Ctrl+PgUp / Ctrl+PgDn switch the tabs from anywhere inside
/// its child.
class TabKeysHarness extends Harness {
  TabKeysHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<TabKeysHarness>(
    'клавіші вкладок',
    _isTabKeys,
    TabKeysHarness.new,
  );

  static bool _isTabKeys(Widget w) => w is TabKeys;

  /// Whether it drives a controlled strip (`TabKeys.controlled`) rather
  /// than the enclosing `AppTabController`.
  bool get isControlled => widgetAs<TabKeys>().onSelected != null;
}

/// Drives `AppTabView`, the tab content of an `AppTabController`.
class AppTabViewHarness extends Harness {
  AppTabViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AppTabViewHarness>(
    'вміст вкладок',
    _isView,
    AppTabViewHarness.new,
  );

  static bool _isView(Widget w) => w is AppTabView;

  /// How many tabs it holds.
  int get pageCount => widgetAs<AppTabView>().children.length;

  /// Whether a swipe is off (a grid inside keeps its horizontal drag): no
  /// pager scrolls the tabs sideways.
  bool get swipeDisabled =>
      inside(find.byType(PageView)).evaluate().isEmpty &&
      inside(find.byType(TabBarView)).evaluate().isEmpty;

  /// The `TabKeys` around the content.
  TabKeysHarness get keysScope => first(TabKeysHarness.kind);

  /// The content switcher (`AppTabSwitch`).
  AppTabSwitchHarness get motion => first(AppTabSwitchHarness.kind);
}

/// `AppTabController`: the controller of a strip and its content.
class AppTabControllerHarness extends Harness {
  AppTabControllerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AppTabControllerHarness>(
    'керування вкладками',
    _isController,
    AppTabControllerHarness.new,
  );

  static bool _isController(Widget w) => w is AppTabController;

  TabController get _controller =>
      AppTabController.of(tester.element(inside(find.byType(TabKeys)).first));

  /// The index of the current tab.
  int get index => _controller.index;

  /// How long the line under the tabs moves.
  Duration get duration => _controller.animationDuration;

  /// Where the line under the tabs is now (`1.4` is between the second and the
  /// third tab).
  double get offset => _controller.animation!.value;
}

/// Drives `AppTabSwitch`: the content of the shown tab comes in from the side
/// of the old one and is opaque from its first frame.
class AppTabSwitchHarness extends Harness {
  AppTabSwitchHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AppTabSwitchHarness>(
    'перемикання вмісту вкладки',
    _isSwitch,
    AppTabSwitchHarness.new,
  );

  static bool _isSwitch(Widget w) => w is AppTabSwitch;

  /// How visible the content is now: the product of the fades between the
  /// switch and its content (`1` if there are none).
  double get opacity {
    final child = widgetAs<AppTabSwitch>().child;
    var opacity = 1.0;
    tester.element(inside(find.byWidget(child)).first).visitAncestorElements((
      e,
    ) {
      final w = e.widget;
      if (w is AppTabSwitch) return false;
      if (w is FadeTransition) opacity *= w.opacity.value;
      if (w is Opacity) opacity *= w.opacity;
      return true;
    });
    return opacity;
  }

  /// How far, in px, the content is from its place now (`+` to the right; `0`
  /// at rest).
  double get slide => tester
      .widget<Transform>(inside(find.byType(Transform)).first)
      .transform
      .getTranslation()
      .x;

  /// The tab it shows.
  int? get index => widgetAs<AppTabSwitch>().index;
}
