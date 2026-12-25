// Harness of `FormGrid`: the fields of a generic form on the responsive
// grid of `FormLayoutPolicy` (groups in columns, fields in tracks).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/form_grid/form_grid.dart';

import '../../../harness_core/harness.dart';

class FormGridHarness extends Harness {
  FormGridHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FormGridHarness>(
    'сітка форми',
    _isGrid,
    FormGridHarness.new,
  );

  static bool _isGrid(Widget w) => w is FormGrid;

  FormGridState get _state => stateAs<FormGridState>();
  FormPlan get _plan => _state.plan!;

  /// Columns of groups the form has at its width.
  int get columns => _plan.columns.length;

  /// Tracks of a column.
  int get tracks => _plan.tracks;

  /// Fewer tracks than a column of a wide form has.
  bool get isNarrow => _plan.narrow;

  /// The group titles, column by column (`null` for a group without a title).
  List<List<String?>> get groupTitles => [
    for (final column in _plan.columns) [for (final g in column) g.title],
  ];

  FormGroupPlan? _group(String? title) {
    for (final column in _plan.columns) {
      for (final g in column) {
        if (g.title == title) return g;
      }
    }
    return null;
  }

  /// The field names of group [title], row by row; empty if there is no such
  /// group.
  List<List<String>> rowsOf(String? title) => [
    for (final row in _group(title)?.rows ?? const <List<FormCell>>[])
      [for (final c in row) c.field.name],
  ];

  /// The field names in grid order: column by column, group by group, row by
  /// row.
  List<String> get fieldOrder => [
    for (final column in _plan.columns)
      for (final g in column)
        for (final row in g.rows)
          for (final c in row) c.field.name,
  ];

  /// Tracks the field [name] spans; 0 when the grid does not show it.
  int tracksOf(String name) {
    for (final column in _plan.columns) {
      for (final g in column) {
        for (final row in g.rows) {
          for (final c in row) {
            if (c.field.name == name) return c.tracks;
          }
        }
      }
    }
    return 0;
  }

  /// Width of a cell of [tracks] tracks at the width of the form.
  double widthOf(int tracks) => _plan.widthOf(tracks);

  /// The on-screen title of group [title].
  WidgetHarness title(String title) =>
      byKey(WidgetHarness.kind, FormGrid.groupKey(title));
}

/// Drives `FormBody`: the fields of a form and what is under them (table parts)
/// in one vertical scroll, with the footer below the scroll.
class FormBodyHarness extends Harness {
  FormBodyHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FormBodyHarness>(
    'тіло форми',
    _isBody,
    FormBodyHarness.new,
  );

  static bool _isBody(Widget w) => w is FormBody;

  /// The box of the content under the fields.
  WidgetHarness get rest => byKey(WidgetHarness.kind, FormBody.restKey);

  /// Whether the body has anything under the fields.
  bool get hasRest => keyed(FormBody.restKey).evaluate().isNotEmpty;

  /// The box at the bottom of the pane, out of the scroll.
  WidgetHarness get footer => byKey(WidgetHarness.kind, FormBody.footerKey);

  /// The scroll view of the fields (with `restInSight`, the pane where the
  /// fields scroll on their own above the rest; on a phone, the single scroll
  /// of the whole body).
  WidgetHarness get fieldsPane => byKey(WidgetHarness.kind, FormBody.scrollKey);

  /// The box under the footer in the single scroll of a phone (the postings
  /// panel of a document).
  WidgetHarness get after => byKey(WidgetHarness.kind, FormBody.afterKey);

  /// Whether the body shows anything under the footer.
  bool get hasAfter => _anywhere(FormBody.afterKey).evaluate().isNotEmpty;

  /// Whether the fields, the rest and the footer are in one scroll (a phone),
  /// that is, the footer is inside the scroll view.
  bool get isOneScroll {
    for (final footer in _anywhere(FormBody.footerKey).evaluate()) {
      var inScroll = false;
      footer.visitAncestorElements((e) {
        inScroll = e.widget.key == FormBody.scrollKey;
        return !inScroll;
      });
      if (inScroll) return true;
    }
    return false;
  }

  /// The box of the rest, the footer or [after] ([FormBody.restKey] …) on
  /// the screen, also while it is scrolled out of sight.
  Rect boxOf(Key key) => tester.getRect(_anywhere(key).first);

  /// Scrolls the body until the box with [key] ([FormBody.restKey] …) is
  /// in sight.
  Future<void> scrollToBox(Key key) async {
    await tester.ensureVisible(_anywhere(key).first);
    await settle();
  }

  /// [key] under the body, scrolled out of sight or not.
  Finder _anywhere(Key key) => find.descendant(
    of: root,
    matching: find.byKey(key, skipOffstage: false),
    skipOffstage: false,
  );

  /// How many field rows ([FormUnit]) the last paint did not show because an
  /// edge of the fields pane cut them.
  int get hiddenUnits {
    final finder = inside(find.byType(FormUnit, skipOffstage: false));
    var hidden = 0;
    for (var i = 0; i < finder.evaluate().length; i++) {
      if (!tester.renderObject<RenderFormUnit>(finder.at(i)).shown) hidden++;
    }
    return hidden;
  }

  /// The boxes of the [FormUnit]s (rows of fields) visible in the fields pane,
  /// in tree order; a unit that the pane edge would cut is not shown.
  List<Rect> get units {
    final finder = inside(find.byType(FormUnit));
    final pane = fieldsPane.rect;
    return [
      for (var i = 0; i < finder.evaluate().length; i++)
        if (tester.renderObject<RenderFormUnit>(finder.at(i)).shown)
          if (tester.getRect(finder.at(i)) case final r when r.overlaps(pane))
            r,
    ];
  }

  /// The empty band at the bottom of the fields pane, from the lowest shown
  /// unit to the pane edge; 0 if no unit is shown.
  double get bandUnderUnits {
    final shown = units;
    if (shown.isEmpty) return 0;
    final lowest = shown.map((u) => u.bottom).reduce((a, b) => a > b ? a : b);
    return fieldsPane.rect.bottom - lowest;
  }

  /// The height of the tallest unit of the fields, shown or not.
  double get tallestUnit => _tallest.size!.height;

  /// Scrolls the pane of the fields until its tallest unit is in the middle.
  Future<void> scrollToTallestUnit() async {
    await Scrollable.ensureVisible(_tallest, alignment: 0.5);
    await settle();
  }

  Element get _tallest =>
      inside(find.byType(FormUnit, skipOffstage: false))
          .evaluate()
          .reduce((a, b) => a.size!.height > b.size!.height ? a : b);

  /// The units shown partly in the pane of the fields: the edge cuts them.
  List<Rect> get cutUnits {
    final pane = fieldsPane.rect;
    bool crosses(Rect u, double y) => u.top < y - 0.5 && u.bottom > y + 0.5;
    return [
      for (final u in units)
        if (crosses(u, pane.top) || crosses(u, pane.bottom)) u,
    ];
  }

  ScrollPosition get _position => tester
      .state<ScrollableState>(inside(find.byType(Scrollable)).first)
      .position;

  /// How far the body scrolls; 0 if everything fits.
  double get scrollExtent => _position.maxScrollExtent;

  /// Scrolls the body back to its start.
  Future<void> scrollToStart() async {
    _position.jumpTo(_position.minScrollExtent);
    await settle();
  }

  /// Scrolls the body down by [pixels].
  Future<void> scrollBy(double pixels) async {
    _position.jumpTo(_position.pixels + pixels);
    await settle();
  }

  /// Scrolls the body to its end.
  Future<void> scrollToEnd() async {
    _position.jumpTo(_position.maxScrollExtent);
    await settle();
  }
}
