// Drives the contents of the help (`HelpContents`): both parts, «Можливості
// програми» and «Облікові правила», their entries, the headings of the open
// page and the line that says why the book is missing.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/help/help_page/help_contents/help_contents.dart';

import '../../../../harness_core/harness.dart';

class HelpContentsHarness extends Harness {
  HelpContentsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<HelpContentsHarness>(
    'зміст довідки',
    _isContents,
    HelpContentsHarness.new,
  );

  static bool _isContents(Widget w) => w is HelpContents;

  /// The entry of the page [id] (`help-page-<id>`: `sales`, `book/trade`).
  WidgetHarness page(String id) =>
      byKey(WidgetHarness.kind, Key('help-page-$id'));

  /// The heading [anchor] of the open page (`help-toc-<anchor>`).
  WidgetHarness heading(String anchor) =>
      byKey(WidgetHarness.kind, Key('help-toc-$anchor'));

  /// The anchor of the open page's heading that has the fill marking the
  /// section the reader is in; `null` if none.
  String? get currentHeading {
    for (final e in inside(find.byType(HelpTocEntry)).evaluate()) {
      final entry = e.widget as HelpTocEntry;
      final key = entry.key;
      if (entry.selected &&
          key is ValueKey<String> &&
          key.value.startsWith('help-toc-')) {
        return key.value.substring('help-toc-'.length);
      }
    }
    return null;
  }

  /// Opens the page [id]: its entry is scrolled into view first.
  Future<void> open(String id) async {
    final entry = page(id);
    await entry.ensureVisible();
    await entry.tap();
  }

  /// Shows the heading [anchor] of the open page from the contents.
  Future<void> openHeading(String anchor) async {
    final entry = heading(anchor);
    await entry.ensureVisible();
    await entry.tap();
  }

  /// The ids of the pages listed whose id starts with [prefix], top to
  /// bottom.
  List<String> pagesStartingWith(String prefix) {
    final out = <({String id, double top})>[];
    for (final e in inside(
      find.byWidgetPredicate(
        (w) =>
            w.key is ValueKey<String> &&
            (w.key! as ValueKey<String>).value.startsWith('help-page-$prefix'),
      ),
    ).evaluate()) {
      final id = (e.widget.key! as ValueKey<String>).value.substring(
        'help-page-'.length,
      );
      final box = e.renderObject! as RenderBox;
      out.add((id: id, top: box.localToGlobal(Offset.zero).dy));
    }
    out.sort((a, b) => a.top.compareTo(b.top));
    return [for (final p in out) p.id];
  }

  /// Whether the entry of [id] is in the visible part of the contents.
  bool showsInView(String id) {
    final list = tester.getRect(
      inside(find.byKey(const Key('help-contents-list'))).first,
    );
    final at = page(id);
    if (!at.exists) return false;
    final r = at.rect;
    return r.top >= list.top - 1 && r.bottom <= list.bottom + 1;
  }

  /// Whether the entry that has the keyboard focus lies wholly in the visible
  /// part of the contents (`false` if the keyboard is not in the contents).
  bool get focusedEntryInView {
    final focused = FocusManager.instance.primaryFocus?.context;
    if (focused == null) return false;
    final list = inside(find.byKey(const Key('help-contents-list')));
    if (list.evaluate().isEmpty) return false;
    final listElement = list.evaluate().first;
    var within = false;
    focused.visitAncestorElements((a) {
      if (a == listElement) within = true;
      return !within;
    });
    if (!within) return false;
    final box = focused.findRenderObject()! as RenderBox;
    final r = box.localToGlobal(Offset.zero) & box.size;
    final view = tester.getRect(list.first);
    return r.top >= view.top - 0.5 && r.bottom <= view.bottom + 0.5;
  }

  /// Whether the title of a part paints its focus ink on its own Material (not
  /// under the colour of the contents).
  bool partHasOwnInk(String name) {
    final title = part(name);
    return find
        .descendant(of: title.root, matching: find.byType(Material))
        .evaluate()
        .isNotEmpty;
  }

  /// The title of a part: `features` or `book` (`help-part-<part>`); a
  /// click folds or unfolds it.
  WidgetHarness part(String name) =>
      byKey(WidgetHarness.kind, Key('help-part-$name'));

  /// The line of the book when it is not there (no login, an older server,
  /// a build without it) or is loading.
  WidgetHarness get bookNote =>
      byKey(WidgetHarness.kind, const Key('help-book-note'));
}
