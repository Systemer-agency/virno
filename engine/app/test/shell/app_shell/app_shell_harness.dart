// Harness for the shell (`AppShell`): the side menu of sections
// (`SideNavigation`), the top bar (database, organization, period, help) and
// the command palette, plus shell lookups on any harness.
import 'dart:ui' show Tristate;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/app_shell.dart';

import '../../core/ui/theme_picker/theme_picker_harness.dart';
import '../../harness_core/harness.dart';
import 'nav_highlight/nav_highlight_harness.dart';

class AppShellHarness extends Harness {
  AppShellHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AppShellHarness>(
    'оболонка',
    _isShell,
    AppShellHarness.new,
  );

  static bool _isShell(Widget w) => w is AppShell;

  // ---- the page ---------------------------------------------------------

  Finder get _pageSheet => inside(find.byKey(const Key('shell-sheet')));

  /// The sheet the page is drawn on.
  Material get pageSheet => _pageSheet.evaluate().single.widget as Material;

  Rect get pageRect => tester.getRect(_pageSheet);

  /// The room beside the menu: the sheet with the paper around it.
  Rect get roomRect =>
      tester.getRect(inside(find.byKey(const ValueKey('shell-beside'))));

  /// The colour of the frame the sheet lies in.
  Color? get frameColor {
    Color? color;
    _pageSheet.evaluate().single.visitAncestorElements((e) {
      if (e.widget case final Material frame) {
        color = frame.color;
        return false;
      }
      return true;
    });
    return color;
  }

  // ---- side menu --------------------------------------------------------

  /// The entry of the section [code]: `section:<code>`, without semantics
  /// by its key `nav-<code>`.
  WidgetHarness section(String code) => byId(
    WidgetHarness.kind,
    'section:$code',
    fallback: byKey(WidgetHarness.kind, Key('nav-$code')).root,
  );

  /// The codes of the sections shown, in order.
  List<String> get sections => [
    for (final e in descendantsOf(element))
      if (e.widget case InkWell(key: ValueKey<String>(:final value))
          when value.startsWith('nav-') && !_commands.contains(value))
        value.substring(4),
  ];

  /// What stands under the sections of the menu and is none of them.
  static const _commands = {'nav-fold', 'nav-logout'};

  /// Clicks the section [code]; in the window of a phone opens «☰» first
  /// when its menu is closed.
  Future<void> openSection(String code) async {
    if (!section(code).exists && navMenuButton.exists) {
      await openNavMenu();
    }
    await revealSection(code);
    await section(code).tap();
  }

  /// Scrolls the menu to the entry of the section [code], if it does not show it
  /// (a low window, a phone held landscape).
  Future<void> revealSection(String code) async {
    if (!section(code).isVisible) await section(code).ensureVisible();
  }

  /// «Розділи» under the page of a phone, «☰» of the top bar when it is held
  /// landscape (`nav-menu`).
  ButtonHarness get navMenuButton =>
      byKey(ButtonHarness.kind, const Key('nav-menu'));

  /// «Згорнути меню» / «Розгорнути меню» under the sections (`nav-fold`).
  WidgetHarness get foldMenuButton =>
      byKey(WidgetHarness.kind, const Key('nav-fold'));

  /// «Вийти» under the sections (`nav-logout`).
  WidgetHarness get logoutButton =>
      byKey(WidgetHarness.kind, const Key('nav-logout'));

  /// The tooltip of a [command] under the sections; `null` without one.
  String? tipOf(WidgetHarness command) {
    String? tip;
    command.element.visitAncestorElements((a) {
      if (a.widget case Tooltip(:final message?)) {
        tip = message;
        return false;
      }
      return a.widget is! SideNavigation;
    });
    return tip;
  }

  /// The bar under the page of a phone held upright.
  PhoneBarHarness get phoneBar => first(PhoneBarHarness.kind);

  /// The «☰» drawer with the side menu (`nav-drawer`).
  WidgetHarness get navDrawer =>
      byKey(WidgetHarness.kind, const Key('nav-drawer'));

  /// Whether the side menu is beside the page (not in a drawer).
  bool get sideMenuBesidePage =>
      exists && sideNavigation.exists && !navDrawer.exists;

  /// Opens a phone's sections with «Розділи» (a tester tap, so the input mode stays;
  /// for a finger use `navMenuButton.touch()`).
  Future<void> openNavMenu() => navMenuButton.tap();

  /// The panel without a menu: «Не вдалося завантажити розділи».
  WidgetHarness get sectionsError => byId(
    WidgetHarness.kind,
    'status:sections-error',
    fallback: byKey(WidgetHarness.kind, const Key('sections-retry')).root,
  );

  /// «Повторити» of [sectionsError].
  Future<void> retrySections() => byId(
    ButtonHarness.kind,
    'action:sections-retry',
    fallback: byKey(ButtonHarness.kind, const Key('sections-retry')).root,
  ).tap();

  /// A finger taps the window at [at] (logical pixels), whatever is there, for
  /// the shell's touch zones.
  Future<void> touchAt(Offset at) async {
    await HarnessFinger.press(() => tester.tapAt(at));
    await settle();
  }

  /// Alt+[digit]: the section by its number (Alt+0 is free).
  Future<void> sectionByKey(int digit) => keys.section(digit);

  /// Presses Alt alone and holds it for [held]; [releaseAlt] lets it go. The
  /// side menu shows its digits while Alt is held.
  Future<void> holdAlt(Duration held) async {
    await keys.down(LogicalKeyboardKey.altLeft);
    await tester.pump(held);
  }

  /// The held Alt let go.
  Future<void> releaseAlt() async {
    await keys.up(LogicalKeyboardKey.altLeft);
    await settle();
  }

  /// Presses [digit] while Alt is held ([holdAlt]); Alt stays down.
  Future<void> digitWithAltHeld(int digit) async {
    await keys.send(
      LogicalKeyboardKey(LogicalKeyboardKey.digit0.keyId + digit),
    );
    await settle();
  }

  // ---- top bar ----------------------------------------------------------

  /// The organization selector.
  WidgetHarness get organization =>
      byKey(WidgetHarness.kind, const Key('org-selector'));

  /// The working period («Березень 2026»).
  ButtonHarness get periodButton =>
      byKey(ButtonHarness.kind, const Key('period-selector'));

  String get periodLabel => periodButton.label;

  /// Opens the month picker of the working period.
  Future<MonthPickerDialogHarness> openPeriod() async {
    await periodButton.tap();
    return screen.monthPicker;
  }

  ButtonHarness get paletteButton =>
      byKey(ButtonHarness.kind, const Key('palette-button'));
  WidgetHarness get appMenu => byKey(WidgetHarness.kind, const Key('app-menu'));
  StatusDotHarness get liveStatus =>
      byKey(StatusDotHarness.kind, const Key('live-status'));

  /// The entry for organization [id] in a phone's «⋮» (open it first).
  ButtonHarness appMenuOrganization(String id) =>
      screen.byKey(ButtonHarness.kind, Key('app-menu-org-$id'));

  /// Opens the app's «⋮» (theme, help, about, databases, settings, exit).
  Future<MenuHarness> openAppMenu() async {
    await appMenu.tap();
    return MenuHarness(tester);
  }

  /// «⋮ → Можливості програми» with the mouse (F1 is the key).
  Future<void> openHelp() async {
    final menu = await openAppMenu();
    await menu.choose(const Key('app-menu-help'));
  }

  /// «⋮ → Тема» with the mouse: the theme list in a window (a bottom sheet on a
  /// phone).
  Future<ThemeListHarness> openThemes() async {
    final menu = await openAppMenu();
    await menu.choose(const Key('app-menu-theme'));
    return ThemeListHarness(tester);
  }

  // ---- the slots of the modules (shell_slots.dart) ----------------------

  /// Whether the shell has the area of the docks: only when a module adds
  /// a dock.
  bool get hasDockArea => has(ShellDockAreaHarness.kind);

  /// The module docks at the right edge.
  ShellDockAreaHarness get docks => first(ShellDockAreaHarness.kind);

  /// The top bar button of a module's action [id] (`top-bar-<id>`).
  ButtonHarness topBarAction(String id) =>
      byKey(ButtonHarness.kind, Key('top-bar-$id'));

  /// The button of the dock [id] drawn over the dialogs, on its place on
  /// the bar (`dialog-top-bar-<id>`).
  ButtonHarness dialogTopBarAction(String id) =>
      screen.byKey(ButtonHarness.kind, Key('dialog-top-bar-$id'));

  /// The face the module gave the button of the dock [id] on the bar.
  WidgetHarness topBarMark(String id) =>
      byKey(WidgetHarness.kind, Key('top-bar-$id-mark'));

  /// The colour of the keyboard focus ring around the face of the button of
  /// dock [id]; `null` if there is no ring.
  Color? topBarFaceRing(String id) {
    for (final e in descendantsOf(topBarAction(id).element)) {
      if (e.widget
          case DecoratedBox(
            :final key,
            decoration: BoxDecoration(:final border?),
          )
          when key == const Key('toolbar-face-ring')) {
        return border.top.color;
      }
    }
    return null;
  }

  /// Whether the button of action [id] is inside a scroll view (it would scroll
  /// away with the page).
  bool topBarActionScrolls(String id) {
    var inside = false;
    topBarAction(id).element.visitAncestorElements((a) {
      if (a.widget is Scrollable) {
        inside = true;
        return false;
      }
      return true;
    });
    return inside;
  }

  /// The keys of the module action buttons on the top bar.
  List<String> get topBarActionKeys => [
    for (final e in descendantsOf(element))
      if (e.widget case IconButton(key: ValueKey<String>(:final value))
          when value.startsWith('top-bar-'))
        value,
  ];

  // ---- semantics --------------------------------------------------------

  /// The focusable semantics tree nodes (the test turns the tree on with
  /// `tester.ensureSemantics()`) that contain both the side menu and the page:
  /// the web engine gives such a node the DOM focus when a non-focusable
  /// element inside it is clicked.
  List<SemanticsNode> get focusableShellNodes {
    final menu = tester.getRect(find.byType(SideNavigation).first);
    final page = topBar.rect;
    final found = <SemanticsNode>[];
    void visit(SemanticsNode node, Matrix4 toWindow) {
      final transform = node.transform == null
          ? toWindow
          : toWindow.multiplied(node.transform!);
      final rect = MatrixUtils.transformRect(transform, node.rect);
      if (node.flagsCollection.isFocused != Tristate.none &&
          rect.contains(menu.center) &&
          rect.contains(page.center)) {
        found.add(node);
      }
      node.visitChildren((c) {
        visit(c, transform);
        return true;
      });
    }

    final root = RendererBinding
        .instance
        .renderViews
        .first
        .owner
        ?.semanticsOwner
        ?.rootSemanticsNode;
    // The root node is in physical pixels.
    if (root != null) {
      visit(
        root,
        Matrix4.diagonal3Values(
          1 / tester.view.devicePixelRatio,
          1 / tester.view.devicePixelRatio,
          1,
        ),
      );
    }
    return found;
  }

  // ---- command palette --------------------------------------------------

  /// Ctrl+K.
  Future<CommandPaletteDialogHarness> openPalette() async {
    await keys.palette();
    return palette;
  }

  CommandPaletteDialogHarness get palette =>
      screen.first(CommandPaletteDialogHarness.kind);
}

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

/// Shell lookups on any harness (the screen, the shell).
extension ShellLookups on Harness {
  TopBarHarness get topBar => screen.first(TopBarHarness.kind);

  SideNavigationHarness get sideNavigation =>
      screen.first(SideNavigationHarness.kind);

  /// The side menu entry of section [code] (`nav-<code>`).
  WidgetHarness navEntry(String code) =>
      screen.byKey(WidgetHarness.kind, Key('nav-$code'));

  /// The working period button (`period-selector`).
  ButtonHarness get periodButton => screen.button(const Key('period-selector'));

  /// The item [code] of kind [kind] (`report`, `processor`, …) of the
  /// section page shown (`section-item-<kind>-<code>`).
  WidgetHarness sectionItem(String kind, String code) =>
      screen.byKey(WidgetHarness.kind, Key('section-item-$kind-$code'));

  /// Opens «Усе в розділі» of the section page, where the list is behind its
  /// button (a section with journals on a wider window).
  Future<void> openSectionIndex() async {
    final toggle = screen.button(const Key('ws-index-toggle'));
    final card = screen.byKey(WidgetHarness.kind, const Key('ws-contents'));
    if (toggle.exists && !card.exists) await toggle.tap();
  }

  /// «+» of a document item of the section page (`section-create-<code>`).
  ButtonHarness sectionCreate(String code) =>
      screen.button(Key('section-create-$code'));
}
