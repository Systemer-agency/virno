import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/page_frame/page_frame.dart';

import '../../../harness_core/harness.dart';

/// `PageFrame`: the title bar of a section, its actions, the busy line.
class PageFrameHarness extends Harness {
  PageFrameHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PageFrameHarness>(
    'сторінка',
    _isPage,
    PageFrameHarness.new,
  );

  static bool _isPage(Widget w) => w is PageFrame;

  PageFrame get _page => widgetAs<PageFrame>();

  /// The title as shown: with « *» of unsaved changes.
  String get title => _page.shownTitle;
  String? get subtitle => _page.subtitle;

  /// The title as it is copied: without « *».
  String get titleToCopy => _page.title;

  /// Whether the title shows the unsaved-changes mark.
  bool get isDirty => _page.dirty;

  /// The frame's buttons: those in its bar, none that appear only on hover.
  int get buttonCount => count(ButtonHarness.kind);

  /// Clicks the title, as a user points somewhere on the page.
  Future<void> tapTitle() => titleText.tap();

  /// Moves the mouse over the title.
  Future<void> hoverTitle() => titleText.hover();

  /// Moves the mouse over the subtitle.
  Future<void> hoverSubtitle() => subtitleText.hover();

  /// The right button on the title: its menu.
  Future<MenuHarness> rightClickTitle() async {
    await titleText.rightClick();
    return MenuHarness(tester);
  }

  /// Right-clicks the subtitle, which opens the same menu.
  Future<MenuHarness> rightClickSubtitle() async {
    await subtitleText.rightClick();
    return MenuHarness(tester);
  }

  /// A finger holds the title, which switches to touch mode and opens the same
  /// menu.
  Future<MenuHarness> holdTitle() async {
    await titleText.touchAndHold();
    return MenuHarness(tester);
  }

  /// The buttons of the title bar (`ActionBar`), in order.
  List<ButtonHarness> get actions {
    final bar = firstOf(inside(find.byType(ActionBar)));
    final n = find
        .descendant(of: bar, matching: find.byWidgetPredicate(_isButton))
        .evaluate()
        .length;
    return [
      for (var i = 0; i < n; i++)
        child(
          ButtonHarness.kind,
          nthOf(
            find.descendant(
              of: bar,
              matching: find.byWidgetPredicate(_isButton),
            ),
            i,
          ),
          'дія №${i + 1}',
        ),
    ];
  }

  static bool _isButton(Widget w) => ButtonHarness.kind.matches(w);

  /// The labels (or tooltips) of the title-bar buttons.
  List<String> get actionLabels => [
    for (final a in actions) a.label.isEmpty ? (a.tooltip ?? '') : a.label,
  ];

  /// The title as laid out (its text).
  WidgetHarness get titleText => where(
    WidgetHarness.ofType<Text>(),
    (t) => t.value == title,
    what: 'заголовок',
  );

  /// The subtitle under the title as laid out.
  WidgetHarness get subtitleText =>
      byKey(WidgetHarness.kind, PageFrame.subtitleKey);

  RenderParagraph? _paragraphOf(WidgetHarness text) {
    for (final d in descendantsOf(text.element)) {
      final r = d.renderObject;
      if (d.widget is RichText && r is RenderParagraph) return r;
    }
    return null;
  }

  static int _linesOf(RenderParagraph? r) {
    if (r == null) return 0;
    final line = r.getFullHeightForCaret(const TextPosition(offset: 0));
    return (r.size.height / line).round();
  }

  /// Whether the title is cut with «…».
  bool get titleIsCut => _paragraphOf(titleText)?.didExceedMaxLines ?? false;

  /// How many lines the title takes.
  int get titleLines => _linesOf(_paragraphOf(titleText));

  RenderParagraph? get _subtitleParagraph => _paragraphOf(subtitleText);

  /// Whether the subtitle is cut with «…»: more text than its lines hold.
  bool get subtitleIsCut => _subtitleParagraph?.didExceedMaxLines ?? false;

  /// How many lines the subtitle takes.
  int get subtitleLines => _linesOf(_subtitleParagraph);

  /// The title bar's action bar as laid out.
  WidgetHarness get actionBar =>
      child(WidgetHarness.kind, firstOf(inside(find.byType(ActionBar))), 'дії');

  /// Whether the actions are on their own line under the title (a narrow
  /// window, a long bar).
  bool get actionsUnderTitle => actionBar.rect.top >= titleText.rect.bottom;

  /// How many lines of buttons the action bar takes.
  int get actionLines {
    final tops = <double>{};
    for (final a in actions) {
      tops.add(a.rect.top.roundToDouble());
    }
    // Buttons of one line may differ by a pixel or two in their tops.
    final sorted = tops.toList()..sort();
    var lines = 0;
    double? last;
    for (final t in sorted) {
      if (last == null || t - last > DsSize.button / 2) lines++;
      last = t;
    }
    return lines;
  }

  /// The title bar's «⋮» (`more-actions`), the single menu of the page's
  /// actions: those no button draws and, in a phone window, those that are not
  /// main buttons there (`ActionFold`).
  ToolbarIconButtonHarness get moreActions =>
      byKey(ToolbarIconButtonHarness.kind, const Key('more-actions'));

  /// Opens [moreActions] with a tester press, which leaves the input mode
  /// unchanged (for a finger, use [touchMoreActions]).
  Future<MenuHarness> openMoreActions() async {
    await moreActions.tap();
    return MenuHarness(tester);
  }

  /// Opens [moreActions] with a finger: the touch mode.
  Future<MenuHarness> touchMoreActions() async {
    await moreActions.touch();
    return MenuHarness(tester);
  }

  /// «←»: the page's own leading button, or else the frame's «Назад»
  /// (`PageFrame.backKey`, shown when the page has somewhere to go back).
  ToolbarIconButtonHarness get backButton => child(
    ToolbarIconButtonHarness.kind,
    ComputedFinder(() {
      if (!exists) return const [];
      final leading = _page.leading;
      if (leading != null) return find.byWidget(leading).evaluate();
      return firstOf(inside(find.byKey(PageFrame.backKey))).evaluate();
    }, '«←»'),
    '«←»',
  );

  /// Whether the busy line is running (`null` if the page has none).
  bool? get isBusy => _page.busy;

  /// The tab order of a form: fields first (`fieldsFirst`).
  bool get fieldsFirst => _page.fieldsFirst;

  Future<void> back() => backButton.tap();
}

/// Lookups of pages by their route, in any harness.
extension PageLookup on Harness {
  /// The `PageFrame` of the router page [route] (the path template:
  /// `/documents/:id`) by its semantics identifier `page:<route>`.
  PageFrameHarness page(String route) =>
      byId(PageFrameHarness.kind, 'page:$route');
}
