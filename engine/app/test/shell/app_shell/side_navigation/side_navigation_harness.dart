import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/side_navigation/side_navigation.dart';

import '../../../harness_core/harness.dart';
import '../nav_highlight/nav_highlight_harness.dart';

/// `SideNavigation`: the side menu of the sections.
class SideNavigationHarness extends Harness {
  SideNavigationHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SideNavigationHarness>(
    'бокове меню',
    _isNav,
    SideNavigationHarness.new,
  );

  static bool _isNav(Widget w) => w is SideNavigation;

  /// The code of the section the menu should highlight.
  String? get selected => widgetAs<SideNavigation>().selected;

  /// The program's mark at the top of the menu: the logo «virno», smaller
  /// in the icon panel.
  BrandLogoHarness get logo => first(BrandLogoHarness.kind);

  /// The logo band at the top of the menu.
  WidgetHarness get brandBand =>
      byKey(WidgetHarness.kind, const Key('nav-brand'));

  /// The digit over the entry of section [code] while Alt alone is held («1»);
  /// `null` if the entry shows none.
  String? keyTipOf(String code) {
    final key = byKey(WidgetHarness.kind, Key('nav-key-$code'));
    return key.exists ? key.text : null;
  }

  /// The menu entry of section [code] (`nav-<code>`).
  WidgetHarness entryOf(String code) =>
      byKey(WidgetHarness.kind, Key('nav-$code'));

  /// The bounds of the digit box over the entry of section [code] while Alt is
  /// held ([keyTipOf]).
  Rect keyTipRectOf(String code) => tester.getRect(
    find
        .descendant(
          of: find.byKey(Key('nav-key-$code')),
          matching: find.byType(DecoratedBox),
        )
        .first,
  );

  /// The bounds of the entry of section [code].
  Rect entryRectOf(String code) => tester.getRect(find.byKey(Key('nav-$code')));

  /// The mark under the selected entry.
  NavHighlightHarness get highlight => first(NavHighlightHarness.kind);

  /// The sections with an entry.
  List<String> get listed => [
    for (final s in widgetAs<SideNavigation>().sections) s.code,
  ];

  /// The bounds of the mark of section [code]: where it is painted when the
  /// section is the selected one.
  Rect fillRectOf(String code) => highlight.rectOf(listed.indexOf(code));

  /// The picture in the entry of section [code].
  GlassIconHarness pictureOf(String code) =>
      entryOf(code).first(GlassIconHarness.kind);

  /// The bounds of the picture in the entry of section [code].
  Rect iconRectOf(String code) => pictureOf(code).rect;

  /// Whether the label of the entry of section [code] is cut by its box (an
  /// ellipsis or a clipped line) because it needs more width than it has.
  bool labelCutOf(String code) {
    final text = find
        .descendant(
          of: find.byKey(Key('nav-$code')),
          matching: find.byType(RichText),
        )
        .first;
    final paragraph = tester.renderObject<RenderParagraph>(text);
    return paragraph.didExceedMaxLines;
  }

  /// The bounds of the entry label of section [code] (the digits of held Alt
  /// are drawn over it and move nothing).
  Rect labelRectOf(String code) => tester.getRect(
    find
        .descendant(
          of: find.byKey(Key('nav-$code')),
          matching: find.byType(Text),
        )
        .first,
  );

  /// The tooltip of the entry of section [code] («Головне · Alt+1»); `null` if
  /// there is none.
  String? tooltipOf(String code) {
    final entry = byKey(WidgetHarness.kind, Key('nav-$code'));
    String? tip;
    entry.element.visitAncestorElements((a) {
      if (a.widget case Tooltip(:final message?)) {
        tip = message;
        return false;
      }
      return a.widget is! SideNavigation;
    });
    return tip;
  }

  /// The current width of the panel (it animates between the icon panel and the
  /// panel with labels).
  double get width => size.width;

  /// The key (`nav-<code>`) of the entry painted as selected: the one the mark
  /// lies under.
  String? get paintedSelectedKey {
    final mark = highlight.drawnRect;
    if (mark == null) return null;
    for (final code in listed) {
      if (entryRectOf(code).contains(mark.center)) return 'nav-$code';
    }
    return null;
  }
}

/// `NavStatus`: what the menu shows without sections.
class NavStatusHarness extends Harness {
  NavStatusHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<NavStatusHarness>(
    'меню без розділів',
    _isStatus,
    NavStatusHarness.new,
  );

  static bool _isStatus(Widget w) => w is NavStatus;

  /// «Повторити»; absent while the menu loads.
  ButtonHarness get retry =>
      byKey(ButtonHarness.kind, const Key('sections-retry'));
}
