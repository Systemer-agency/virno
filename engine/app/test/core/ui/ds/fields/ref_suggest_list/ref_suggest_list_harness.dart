import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `RefSuggestList`, the list under a reference field: the matches,
/// «Створити «…»» and «Відкрити список». It never has the focus, since the keys
/// go to the field; the harness reads what the list shows and clicks its rows.
class RefSuggestListHarness extends Harness {
  RefSuggestListHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RefSuggestListHarness>(
    'список підказок поля-посилання',
    _isList,
    RefSuggestListHarness.new,
  );

  static bool _isList(Widget w) => w is RefSuggestList;

  RefSuggestList get _list => widgetAs<RefSuggestList>();

  /// The matches as shown, top to bottom.
  List<String> get rows => [for (final r in _list.rows) r.title];

  /// The highlighted parts of each match (what the typed text found in
  /// it), top to bottom.
  List<List<String>> get marked => [
    for (final m in all(MatchTextHarness.kind)) m.marked,
  ];

  /// The fill of the highlighted parts of each match, top to bottom; `null` for
  /// a match with nothing highlighted.
  List<Color?> get markFills => [
    for (final m in all(MatchTextHarness.kind)) m.markStyle?.backgroundColor,
  ];

  /// What tells each match from its namesakes (the code, ЄДРПОУ).
  List<String> get details => [for (final r in _list.rows) r.detail];

  /// The position under the cursor: a match, then «Створити», then
  /// «Відкрити список».
  int get cursor => _list.cursor;

  bool get cursorOnCreate => _list.canCreate && cursor == _list.createIndex;
  bool get cursorOnOpenList => cursor == _list.openListIndex;
  bool get canCreate => _list.canCreate;

  /// Why the create row cannot run (a missing right); `null` if it can.
  String? get createRefused => _list.createRefused;
  bool get isLoading => _list.loading;
  String get createLabel => _list.createLabel;
  String get openListLabel => _list.openListLabel;

  /// The fill of the list (its first `Material`, the panel).
  Color? get fill =>
      first(WidgetHarness.ofType<Material>()).widgetAs<Material>().color;

  /// «Нічого не знайдено», «Пошук…» or an error; `null` with matches.
  String? get status => _list.status;

  /// The maximum height the field gave the list; `null` if none.
  double? get maxHeight => _list.maxHeight;

  /// The box of «Створити «…»» on the screen.
  Rect get createRowRect =>
      tester.getRect(inside(find.byKey(const Key('ref-suggest-create'))));

  /// The box of «Відкрити список» on the screen.
  Rect get openListRowRect =>
      tester.getRect(inside(find.byKey(const Key('ref-suggest-open-list'))));

  /// Whether the permanent rows name their keys («Ins», «F4»).
  bool get showsKeys => inside(find.text('F4')).evaluate().isNotEmpty;

  Future<void> _click(String label) async {
    await tester.tap(inside(find.text(label)));
    await settle();
  }

  /// A click on the match [title].
  Future<void> clickRow(String title) => _click(title);

  /// A click on «Створити «…»».
  Future<void> clickCreate() => _click(createLabel);

  /// A click on «Відкрити список».
  Future<void> clickOpenList() => _click(openListLabel);
}

/// A reference field's list on screen (it is in the overlay, not below the
/// field in the tree).
extension RefSuggestLookup on Harness {
  /// The open list, or the list of the field [name] when given.
  RefSuggestListHarness refSuggest([String? name]) => name == null
      ? screen.last(RefSuggestListHarness.kind)
      : screen.byKey(RefSuggestListHarness.kind, ValueKey('ref-suggest:$name'));

  /// Whether a list of a reference field is open.
  bool get hasRefSuggest => screen.has(RefSuggestListHarness.kind);

  /// Lets the pause after typing pass and the list for the typed text
  /// arrive.
  Future<void> awaitRefSuggest() async {
    await tester.pump(const Duration(milliseconds: 150));
    await settle();
  }
}
