// Harness of the frame of «Опис API» (`ApiDocsFrame`): the contents with
// the search on the left, the page on the right, the results of a search,
// and the keys that move between them.
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/api_docs/api_docs_frame/api_docs_frame.dart';
import 'package:oblik/features/api_docs/api_docs_frame/api_search_results.dart';

import '../../../harness_core/harness.dart';

class ApiDocsFrameHarness extends Harness {
  ApiDocsFrameHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ApiDocsFrameHarness>(
    'опис API',
    _isFrame,
    ApiDocsFrameHarness.new,
  );

  static bool _isFrame(Widget w) => w is ApiDocsFrame;

  /// The page shown on the right: the page of the route, or the results
  /// while the search has text.
  PageFrameHarness get page => first(PageFrameHarness.kind);

  String get title => page.title;
  String? get subtitle => page.subtitle;

  /// «←» of the page.
  ButtonHarness get backButton => button(const Key('api-docs-back'));

  /// «Зміст» on a phone (`api-docs-contents`): the contents or the page in
  /// turn.
  ButtonHarness get contentsButton => button(const Key('api-docs-contents'));

  /// The search over the contents (`api-docs-search`).
  DsSearchFieldHarness get searchField =>
      byKey(DsSearchFieldHarness.kind, const Key('api-docs-search'));

  /// Types [query] into the search and lets it run.
  Future<void> search(String query) => searchField.search(
    query,
    debounce: ApiDocsFrame.searchDelay + const Duration(milliseconds: 50),
  );

  /// The contents: the overview, the model, the recipes, the modules and
  /// the namespaces (`grid:apiDocs.nav`).
  DenseTableHarness get nav => grid('apiDocs.nav');

  /// Whether the results of a search replace the page.
  bool get isSearching => has(_results);

  static final _results = HarnessKind<WidgetHarness>(
    'результати пошуку',
    (w) => w is ApiSearchResults,
    WidgetHarness.new,
  );

  /// What the search found (`grid:apiDocs.search`).
  DenseTableHarness get results => grid('apiDocs.search');

  /// Where the search looks (`hint` of `api.search`), above the results.
  NoticeBannerHarness get searchHint =>
      byKey(NoticeBannerHarness.kind, const Key('api-search-hint'));

  bool get hasSearchHint => hasId('status:api-search-hint');

  /// «Знайдено: 9 · шукали за словами: пдфо».
  String get searchSummary =>
      byKey(WidgetHarness.kind, const Key('api-search-summary')).text;

  /// «Відкрити» of the results.
  ButtonHarness get openButton => button(const Key('action-open'));

  /// Where the keyboard is.
  bool get searchHasFocus => searchField.hasFocus;
  bool get navHasFocus => nav.hasFocus;

  /// What decides the role of the `page:<route>` node in the browser: its
  /// actions, flags and whether it has a label. When a node's role changes, the
  /// web engine re-creates its element, which loses the identifier.
  String pageNodeShape(String id) {
    final found = idFinder(id).evaluate();
    if (found.isEmpty) {
      throw HarnessFailure('$description: немає вузла «$id».');
    }
    final data = found.first.renderObject!.debugSemantics!.getSemanticsData();
    return 'actions=${data.actions} flags=${data.flagsCollection} '
        'label=${data.label.isNotEmpty}';
  }

  /// Waits out the period in which the page takes the keyboard back
  /// ([ApiDocsFrame.keepFocusFor]), on the clock of the test, which the frames
  /// of the page follow.
  Future<void> waitPastKeepFocus() async {
    await pump(ApiDocsFrame.keepFocusFor + const Duration(milliseconds: 100));
    await pump();
  }

  /// Esc goes back: it closes the search first, then the page.
  Future<void> back() => keys.escape();

  /// Alt+← does the same.
  Future<void> backByArrow() => keys.alt(LogicalKeyboardKey.arrowLeft);

  /// F6 moves the keyboard to the other pane.
  Future<void> switchPane() => keys.press(LogicalKeyboardKey.f6);

  /// Types letters outside a field, each after the frame of the previous one
  /// (they continue in the search), then waits for the pause of the search.
  /// Once the search has the keyboard, a test types the rest as the web does:
  /// as a key whose text never arrives (`refKeepsTypedKeys`).
  Future<void> typeAhead(String text) async {
    for (final ch in text.split('')) {
      await keys.typeKeys(ch);
    }
    await pump(ApiDocsFrame.searchDelay + const Duration(milliseconds: 50));
    await settle();
  }
}

/// Whether [text] under [scope] is cut off (an ellipsis, a line that does not
/// fit): every paragraph with exactly that text is checked. A missing text is a
/// failure, not «not cut».
bool textIsCut(Harness scope, String text) {
  var found = false;
  for (final e in scope.inside(find.byType(RichText)).evaluate()) {
    final r = e.renderObject;
    if (r is! RenderParagraph || r.text.toPlainText() != text) continue;
    found = true;
    if (r.didExceedMaxLines) return true;
  }
  if (!found) {
    throw HarnessFailure('${scope.description}: немає тексту «$text».');
  }
  return false;
}
