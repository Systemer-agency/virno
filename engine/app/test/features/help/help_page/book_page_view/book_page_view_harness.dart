// Drives a page of the book of accounting rules in the help (`BookPageView`):
// its text as far as it has loaded, the links in it, the tables that scroll
// sideways, and the line of a part that failed.
import 'package:flutter/gestures.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/help/help_page/book_page_view/book_page_view.dart';

import '../../../../harness_core/harness.dart';

class BookPageViewHarness extends Harness {
  BookPageViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BookPageViewHarness>(
    'сторінка облікових правил',
    _isView,
    BookPageViewHarness.new,
  );

  static bool _isView(Widget w) => w is BookPageView;

  /// The frame: its title and subtitle.
  PageFrameHarness get frame => first(PageFrameHarness.kind);

  /// The id of the page shown.
  String get pageId => widgetAs<BookPageView>().id;

  /// The pieces of [text] in links of the page that are built (the list is
  /// lazy: only those near the view).
  Iterable<TextSpan> _spans(String text, {bool part = false}) sync* {
    for (final e in inside(find.byType(RichText)).evaluate()) {
      final spans = <TextSpan>[];
      (e.widget as RichText).text.visitChildren((span) {
        final own = span is TextSpan ? span.text ?? '' : '';
        if (span is TextSpan && (part ? own.contains(text) : own == text)) {
          spans.add(span);
        }
        return true;
      });
      yield* spans;
    }
  }

  /// Whether [text] is shown as a link (it has its own tap handler).
  bool isLink(String text) =>
      _spans(text, part: true).any((s) => s.recognizer != null);

  /// Whether [text] is in the text that is built (as text or a link).
  bool hasSpan(String text) => _spans(text, part: true).isNotEmpty;

  /// Follows the link [text] as a click on it does (through the recognizer of
  /// its span).
  Future<void> openLink(String text) async {
    final span = _spans(text).where((s) => s.recognizer != null).firstOrNull;
    if (span == null) {
      throw HarnessFailure('$description: немає посилання «$text».');
    }
    (span.recognizer! as TapGestureRecognizer).onTap!();
    await settle();
  }

  /// How far the first wide table is scrolled sideways.
  double get tableScrolled {
    final tables = inside(
      find.byWidgetPredicate(
        (w) =>
            w is SingleChildScrollView && w.scrollDirection == Axis.horizontal,
      ),
    );
    final state = tester.state<ScrollableState>(
      find
          .descendant(of: tables.first, matching: find.byType(Scrollable))
          .first,
    );
    return state.position.pixels;
  }

  /// Whether the page is scrolled to its very end.
  bool get atEnd {
    final list = inside(find.byKey(Key('book-page-$pageId')));
    final p = tester
        .state<ScrollableState>(
          find.descendant(of: list, matching: find.byType(Scrollable)).first,
        )
        .position;
    return p.pixels >= p.maxScrollExtent - 1;
  }

  /// How far the page is scrolled down.
  double get scrolled {
    final list = inside(find.byKey(Key('book-page-$pageId')));
    final state = tester.state<ScrollableState>(
      find.descendant(of: list, matching: find.byType(Scrollable)).first,
    );
    return state.position.pixels;
  }

  /// Whether the text of [heading] is in view now.
  bool showsHeadingInView(String heading) {
    final f = inside(find.text(heading));
    if (f.evaluate().isEmpty) return false;
    final list = tester.getRect(
      inside(find.byKey(Key('book-page-$pageId'))).first,
    );
    final at = tester.getRect(f.first);
    return at.top >= list.top - 1 && at.bottom <= list.bottom + 1;
  }

  /// The number of tables that scroll sideways on their own (a horizontal
  /// scroll view around the table).
  int get sidewaysTables => inside(
    find.byWidgetPredicate(
      (w) => w is SingleChildScrollView && w.scrollDirection == Axis.horizontal,
    ),
  ).evaluate().length;

  /// The headings of the rule highlighted after it was copied; empty if none.
  List<String> get litHeadings => stateAs<BookPageViewState>().litHeadings;

  /// The page before the login: the line and «Увійти».
  WidgetHarness get signedOut =>
      byKey(WidgetHarness.kind, const Key('book-page-signed-out'));

  /// «Увійти» of the page before the login.
  ButtonHarness get signInButton =>
      byKey(ButtonHarness.kind, const Key('book-page-sign-in'));

  /// «Копіювати правило» beside the heading [anchor].
  ButtonHarness copyRule(String anchor) =>
      byKey(ButtonHarness.kind, Key('book-copy-$anchor'));

  /// Whether the page itself is no wider than [width] (only its tables
  /// scroll sideways).
  bool fitsWidth(double width) => rect.right <= width + 0.5;

  /// The line of a part that failed to load, with «Повторити».
  WidgetHarness get partError =>
      byKey(WidgetHarness.kind, const Key('book-page-error'));

  /// Its «Повторити».
  Future<void> retryPart() => partError.first(ButtonHarness.kind).tap();
}
