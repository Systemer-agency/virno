// Drives the search of a section: its field and its results.
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/sections/section_page/section_search/section_search.dart';

import '../../../../harness_core/harness.dart';

class SectionSearchFieldHarness extends Harness {
  SectionSearchFieldHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SectionSearchFieldHarness>(
    'пошук у розділі',
    _isField,
    SectionSearchFieldHarness.new,
  );

  static bool _isField(Widget w) => w is SectionSearchField;

  DsSearchFieldHarness get field => first(DsSearchFieldHarness.kind);

  /// The text of the field.
  String get query => field.text;

  /// The hint of the empty field.
  String? get hint => field.widgetAs<DsSearchField>().hint;
}

class SectionSearchResultsHarness extends Harness {
  SectionSearchResultsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SectionSearchResultsHarness>(
    'результати пошуку в розділі',
    _isResults,
    SectionSearchResultsHarness.new,
  );

  static bool _isResults(Widget w) => w is SectionSearchResults;

  /// The result [i] of «У розділі».
  WidgetHarness hit(int i) =>
      byKey(WidgetHarness.kind, Key('ws-search-hit-$i'));

  /// The «У розділі» result texts, each `<name> <place>`.
  List<String> get hits => [
    for (var i = 0; byKeyExists(Key('ws-search-hit-$i')); i++) hit(i).text,
  ];

  /// The document [i] found.
  WidgetHarness document(int i) =>
      byKey(WidgetHarness.kind, Key('ws-search-doc-$i'));

  List<String> get documents => [
    for (var i = 0; byKeyExists(Key('ws-search-doc-$i')); i++) document(i).text,
  ];

  /// «Показати всі документи».
  ButtonHarness get allDocuments =>
      button(const Key('ws-search-all-documents'));

  bool byKeyExists(Key key) => keyed(key).evaluate().isNotEmpty;

  /// The index of the result that has the keyboard (the hits first, then the
  /// documents); `null` if none does.
  int? get focused {
    final hits = this.hits.length;
    for (var i = 0; i < hits; i++) {
      if (hit(i).hasFocus) return i;
    }
    for (var j = 0; byKeyExists(Key('ws-search-doc-$j')); j++) {
      if (document(j).hasFocus) return hits + j;
    }
    return null;
  }
}
