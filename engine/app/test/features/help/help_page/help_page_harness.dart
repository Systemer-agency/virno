// Harness of «Можливості програми» (`HelpPage`): the contents with the
// search and the status of each page, the page open on the right and the
// results of a search.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/page_frame/page_frame.dart' show PageFrame;
import 'package:oblik/features/help/help_page/help_page.dart';

import '../../../harness_core/harness.dart';
import 'book_page_view/book_page_view_harness.dart';
import 'help_contents/help_contents_harness.dart';
import 'help_find_bar/help_find_bar_harness.dart';
import 'help_table/help_table_harness.dart';
import 'help_search_results/help_search_results_harness.dart';

class HelpPageHarness extends Harness {
  HelpPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<HelpPageHarness>(
    'довідка',
    _isPage,
    HelpPageHarness.new,
  );

  static bool _isPage(Widget w) => w is HelpPage;

  /// The search over the pages (`help-search`).
  DsSearchFieldHarness get searchField =>
      byKey(DsSearchFieldHarness.kind, const Key('help-search'));

  /// Types [query] into the search and lets it run.
  Future<void> search(String query) =>
      searchField.search(query, debounce: const Duration(milliseconds: 300));

  /// The entry of the page [id] in the contents (`help-page-<id>`).
  WidgetHarness pageEntry(String id) =>
      byKey(WidgetHarness.kind, Key('help-page-$id'));

  /// The heading [anchor] of the open page in the contents
  /// (`help-toc-<anchor>`).
  WidgetHarness tocEntry(String anchor) =>
      byKey(WidgetHarness.kind, Key('help-toc-$anchor'));

  /// The card of the page [id] among the search results (`help-hit-<id>`).
  TitledCardHarness hit(String id) =>
      byKey(TitledCardHarness.kind, Key('help-hit-$id'));

  /// Opens the page of the hit [id] (a click on its title).
  Future<void> openHit(String id) => hit(id).heading.tap();

  /// «Зміст» on a phone (`help-contents`): the contents or the page in turn.
  ButtonHarness get contentsButton =>
      byKey(ButtonHarness.kind, const Key('help-contents'));

  /// The frame of the right side: the open page or the search results.
  PageFrameHarness get page => last(PageFrameHarness.kind);

  /// The contents of both parts.
  HelpContentsHarness get contents => first(HelpContentsHarness.kind);

  /// The open page of the book.
  BookPageViewHarness get book => first(BookPageViewHarness.kind);

  /// The results of the search.
  HelpSearchResultsHarness get results => first(HelpSearchResultsHarness.kind);

  /// «←» «Назад» of the page frame (`PageFrame.backKey`: the frame puts it
  /// there with the way back of the help) and «Вперед» among the actions, while
  /// there is a page to go forward to.
  ButtonHarness get backButton => byKey(ButtonHarness.kind, PageFrame.backKey);

  /// How many «←» the window shows (one, never two side by side).
  int get backButtons =>
      all(ButtonHarness.kind)
          .where((b) => b.tooltip?.startsWith('Назад') ?? false)
          .length;
  ButtonHarness get forwardButton =>
      byKey(ButtonHarness.kind, const Key('help-forward'));

  /// What has the keyboard focus in the text of the page: the text of a link or
  /// the key of a button (`book-copy-<anchor>`); `null` if nothing.
  String? get readerTarget {
    final f = inside(find.byType(HelpReader));
    final e = f.evaluate();
    if (e.isEmpty) return null;
    return (e.first as StatefulElement).state is HelpReaderState
        ? ((e.first as StatefulElement).state as HelpReaderState).standsOn
        : null;
  }

  /// The frames the reader draws round its target, one a line (in the box
  /// of the target).
  List<Rect> get readerFrames {
    final e = inside(find.byType(HelpReader)).evaluate();
    if (e.isEmpty) return const [];
    final state = (e.first as StatefulElement).state;
    return state is HelpReaderState ? state.frames : const [];
  }

  /// Tab / Shift+Tab.
  Future<void> tab() => keys.tab();
  Future<void> shiftTab() => keys.shiftTab();

  /// Ctrl+A, then Ctrl+C: the whole page.
  Future<void> copyPage() async {
    await keys.ctrl(LogicalKeyboardKey.keyA);
    await keys.ctrl(LogicalKeyboardKey.keyC);
  }

  /// Ctrl+Shift+C copies the rule that the reader is at.
  Future<void> copyRule() => keys.ctrlShift(LogicalKeyboardKey.keyC);

  // ---- keys ------------------------------

  /// Ctrl+Shift+F moves to the search of the whole help.
  Future<void> searchByKey() => keys.ctrlShift(LogicalKeyboardKey.keyF);

  /// Ctrl+F opens the search on the open page.
  Future<void> findByKey() => keys.ctrl(LogicalKeyboardKey.keyF);

  /// Ctrl+F and [text] at once, within one frame (a fast typist).
  Future<void> findAndType(String text) =>
      keys.ctrlThenType(LogicalKeyboardKey.keyF, text);

  /// Ctrl+Shift+F and [text] at once, within one frame.
  Future<void> searchAndType(String text) => keys.keyThenType(
    LogicalKeyboardKey.keyF,
    text,
    modifiers: [LogicalKeyboardKey.controlLeft, LogicalKeyboardKey.shiftLeft],
  );

  /// The search on the open page (Ctrl+F).
  HelpFindBarHarness get findBar => first(HelpFindBarHarness.kind);

  /// «Знайти на сторінці» in the page title: the same search for a finger,
  /// which has no Ctrl+F.
  ButtonHarness get findOnPageButton =>
      byKey(ButtonHarness.kind, const Key('help-find-on-page'));

  /// F3 / Shift+F3 go to the next / previous match (from the text too).
  Future<void> findNext() => keys.press(LogicalKeyboardKey.f3);
  Future<void> findPrevious() => keys.shift(LogicalKeyboardKey.f3);

  HelpReaderState? get _reader {
    final e = inside(find.byType(HelpReader)).evaluate();
    if (e.isEmpty) return null;
    final state = (e.first as StatefulElement).state;
    return state is HelpReaderState ? state : null;
  }

  /// The search on the page as the reader sees it: the text of the current
  /// match as drawn, its number (from 1) and the number of matches on the page;
  /// `null` if the search is closed.
  ({String? current, int at, int total})? get found => _reader?.found;

  /// How many matches are drawn lit.
  int get litMatches => _reader?.litMatches ?? 0;

  /// Whether the current match is wholly in view.
  bool get currentMatchInView => _reader?.currentInView ?? false;

  /// How far the text of the open page is scrolled down, in pixels.
  double get pageOffset {
    final e = inside(find.byType(HelpReader)).evaluate();
    if (e.isEmpty) return 0;
    final controller = (e.first.widget as HelpReader).controller;
    return controller.hasClients ? controller.offset : 0;
  }

  /// The tables of the open page.
  List<HelpTableHarness> get tables => all(HelpTableHarness.kind);

  /// Esc closes the search, then goes back.
  Future<void> escape() => keys.escape();

  /// Alt+← goes back.
  Future<void> back() => keys.alt(LogicalKeyboardKey.arrowLeft);

  /// Alt+→ goes forward.
  Future<void> forward() => keys.alt(LogicalKeyboardKey.arrowRight);

  /// F6 switches between the contents and the page.
  Future<void> switchPane() => keys.press(LogicalKeyboardKey.f6);

  /// Whether the keyboard is in the search field.
  bool get searchHasFocus => searchField.hasFocus;

  /// Whether the keyboard is in the contents.
  bool get contentsHaveFocus => contents.hasFocus;

  /// Whether the keyboard is in the open page or the results.
  bool get pageHasFocus => page.hasFocus;
}
