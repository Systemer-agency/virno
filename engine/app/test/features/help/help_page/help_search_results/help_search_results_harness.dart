// Drives the results of the help search (`HelpSearchResults`): the hits of both
// parts in one list, the part each comes from, and the lines about the book
// (loading, no login, more hits, a failure).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/help/help_page/help_search_results/help_search_results.dart';

import '../../../../harness_core/harness.dart';

class HelpSearchResultsHarness extends Harness {
  HelpSearchResultsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<HelpSearchResultsHarness>(
    'результати пошуку в довідці',
    _isResults,
    HelpSearchResultsHarness.new,
  );

  static bool _isResults(Widget w) => w is HelpSearchResults;

  /// The card of the page [id] (`help-hit-<id>`).
  TitledCardHarness hit(String id) =>
      byKey(TitledCardHarness.kind, Key('help-hit-$id'));

  /// The title of a part (`features`, `book`) as a widget: shown or not.
  WidgetHarness part(String part) =>
      byKey(WidgetHarness.kind, Key('help-search-part-$part'));

  /// The title of a part (`features`, `book`) with its count.
  String partTitle(String part) =>
      byKey(WidgetHarness.kind, Key('help-search-part-$part')).text;

  /// The line over the parts: how many each has found.
  String get summary =>
      byKey(WidgetHarness.kind, const Key('help-search-summary')).text;

  /// «Показати всі» of a part.
  Future<void> showAll(String part) async {
    final b = byKey(ButtonHarness.kind, Key('help-search-all-$part'));
    await b.ensureVisible();
    await b.tap();
  }

  /// Opens the fragment [n] of the hit [id] (its page at the heading the
  /// fragment is under).
  Future<void> openFragment(String id, [int n = 0]) async {
    final inks = find.descendant(
      of: hit(id).root,
      matching: find.byType(InkWell),
    );
    // The first is the card itself.
    await tester.tap(inks.at(n + 1));
    await settle();
  }

  /// The ids of the pages found, top to bottom.
  List<String> get hitIds {
    final out = <({String id, double top})>[];
    for (final e in inside(
      find.byWidgetPredicate(
        (w) =>
            w.key is ValueKey<String> &&
            (w.key! as ValueKey<String>).value.startsWith('help-hit-'),
      ),
    ).evaluate()) {
      final id = (e.widget.key! as ValueKey<String>).value.substring(
        'help-hit-'.length,
      );
      final box = e.renderObject! as RenderBox;
      out.add((id: id, top: box.localToGlobal(Offset.zero).dy));
    }
    out.sort((a, b) => a.top.compareTo(b.top));
    return [for (final h in out) h.id];
  }

  /// The line about the book: `loading`, `note` (no login, an older
  /// server), `more` (more pages than shown), `error` (with «Повторити»).
  WidgetHarness bookLine(String which) =>
      byKey(WidgetHarness.kind, Key('help-search-book-$which'));

  /// «Повторити» of the failed search in the book.
  Future<void> retryBook() => bookLine('error').first(ButtonHarness.kind).tap();
}
