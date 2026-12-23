// The rules that the generic run of the screens checks on every screen (UX-R1
// «Бюджет макета»): a closed list, and for each rule a lookup of its breaches
// on the current screen. The run (`test/architecture/screens/`) walks the
// screens of the fixture at 1280×700 and 1920×1080; which rules it asserts and
// which it only reports is defined in one place, [ScreenRule.state].
//
// A harness never asserts (test/architecture/a4_rules.dart): these are lookups,
// and the checks are in the tests.

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart'
    show Card, Dialog, FilledButton, Material;
import 'package:oblik/core/ui/ds/semantics_id.dart' show keyName;
import 'package:oblik/core/ui/ds/dialogs/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/form_grid/form_body.dart' show FormUnit;

import 'harness.dart';

/// Whether the run asserts a rule or only reports its breaches.
enum RuleState {
  /// Clean on every screen of the fixture: a breach fails the run.
  gate,

  /// Breaches exist on the screens as they are; the run writes them to the
  /// report (`SCREENS_REPORT=<file>`), the change that fixes the class
  /// moves the rule to [gate] the day it is merged.
  reports,
}

/// A rule of the generic screen run.
enum ScreenRule {
  /// No sum is truncated: neither by «…» nor by a cut line or width.
  sumCut('UX-R2', 'сума обрізана'),

  /// No label of a column header is cut.
  headerCut('UX-R2', 'підпис шапки таблиці обрізано'),

  /// No caption is truncated: a field label, a title, a button, a tab, a menu
  /// entry (a name in a table cell may end with «…», because the cell shows it
  /// whole on hover and in the card).
  textCut('UX-R2', 'підпис обрізано'),

  /// UX-R1 and «Увесь інтерфейс займає всю площу вікна»: a
  /// journal, a table part, a report does not leave an empty strip under it
  /// or to its right.
  emptyStrip('UX-R1', 'порожня смуга біля таблиці'),

  /// Every field is in sight or comes into sight by scrolling; none is
  /// cut off by a fixed height or covered by another part of the screen.
  fieldUnreachable('UX-R1', 'поле недосяжне'),

  /// No part of the screen is laid out wider or taller than its space
  /// (`A RenderFlex overflowed by …`: the rest cannot be seen). The run
  /// collects these from the layout errors while it looks at a screen
  /// ([overflowBreach]).
  overflow('UX-R1', 'вміст не вміщається у своє місце'),

  /// The main table of a document or a card shows at least
  /// [ScreenRules.tableBudgetRows] rows (or all it has) at 1280×700.
  tableBudget('UX-R1', 'головна таблиця показує менше 8 рядків'),

  /// A button that the shell keeps above dialogs («Повідомити про проблему»,
  /// the buttons of the docks) covers nothing in the header of a dialog that
  /// fills the window: its title, its «Назад», its buttons (a phone, the
  /// «Історія змін» of a card, «Друк таблиці з екрана…»).
  coveredHeader('UX-R1', 'кнопка оболонки закриває шапку діалогу'),

  /// Ctrl+Enter confirms the main button of a dialog, unless the button is
  /// dangerous. The main button of `AppDialog` / `AppCard` is a
  /// `DialogPrimary`, which binds the key (the compiler enforces it); what
  /// remains to find is a button that looks like a main one (`FilledButton`)
  /// placed in the row beside it, outside `DialogPrimary`, which no key
  /// presses.
  dialogSubmit('UX-R3', 'Ctrl+Enter не підтверджує діалог'),

  /// Every interactive node of the semantics tree (a button, a field, a check
  /// box, a row, a link) has its identifier (`flt-semantics-identifier` on the
  /// web).
  semanticsId('UX-R9', 'інтерактивний вузол без ідентифікатора');

  const ScreenRule(this.code, this.what);

  /// The code of the screen rule.
  final String code;

  /// What a breach is, for a bookkeeper's eye.
  final String what;

  /// Whether the run asserts the rule. All the rules are set in this one place:
  /// a rule moves to [RuleState.gate] with the change that brings its breaches
  /// to zero (no lists of screens or lines are kept).
  RuleState get state => switch (this) {
    // No breach on any screen of the run
    fieldUnreachable ||
    sumCut ||
    headerCut ||
    textCut ||
    emptyStrip ||
    overflow ||
    tableBudget ||
    coveredHeader ||
    // The main button of every dialog is its DialogPrimary (the compiler
    // enforces it), and no stray main button is left.
    dialogSubmit => RuleState.gate,
    // The components of the package set their identifiers themselves; the cells
    // and the headers of the tables take them from GridColumn.id, and the
    // divider of a split pane has none yet. The rule moves to the gate once the
    // run reports none.
    semanticsId => RuleState.reports,
  };
}

/// A breach of a [rule] on a screen.
class ScreenBreach {
  const ScreenBreach(this.rule, this.place, this.detail);

  /// `null` if this is not a breach but a note of the run (a screen for which
  /// the fixture has no data).
  final ScreenRule? rule;

  /// Where on the screen: a semantics identifier, a label, a column.
  final String place;

  /// What exactly: the text, the size of the strip, the key.
  final String detail;

  @override
  String toString() => '${rule?.code} ${rule?.name}: $place — $detail';
}

/// A number as a sum shows it: «12 345 678,90», «-1 234,00», «20 %».
final _number = RegExp(r'^[-−]?\d+([.,]\d+)?\s?%?$');

/// The [ScreenRule.overflow] breach that a layout error reports; `null` if the
/// error is of another kind.
ScreenBreach? overflowBreach(FlutterErrorDetails details) {
  final message = details.exceptionAsString();
  final by = RegExp(r'overflowed by ([\d.]+) pixels on the (\w+)')
      .firstMatch(message);
  if (by == null) return null;
  final where = RegExp(r'(lib/[\w/]+\.dart):(\d+)')
      .firstMatch(details.toString());
  return ScreenBreach(
    ScreenRule.overflow,
    where == null ? '(невідомо)' : '${where[1]}:${where[2]}',
    'переповнення на ${double.parse(by[1]!).round()} px (${by[2]})',
  );
}

/// The breaches of the rules on the screen as it is now.
extension ScreenRules on ScreenHarness {
  /// The rows the main table of a document or a card shows at 1280×700.
  static const tableBudgetRows = 8;

  /// The size of the window, in logical pixels.
  Rect get window =>
      Offset.zero & (tester.view.physicalSize / tester.view.devicePixelRatio);

  /// The breaches of UX-R2: [ScreenRule.sumCut], [ScreenRule.headerCut],
  /// [ScreenRule.textCut].
  List<ScreenBreach> cutBreaches() {
    final out = <ScreenBreach>[];
    for (final c in clippedTexts()) {
      if (!c.rect.overlaps(window)) continue;
      final text = c.text.trim();
      if (text.isEmpty) continue;
      final plain = text.replaceAll(RegExp(r'[\s  ]'), '');
      final rule = _number.hasMatch(plain)
          ? ScreenRule.sumCut
          : c.header
          ? ScreenRule.headerCut
          : c.inCell
          ? null
          : ScreenRule.textCut;
      if (rule == null) continue;
      if (rule == ScreenRule.textCut && c.inTooltip) continue;
      out.add(ScreenBreach(rule, c.place.isEmpty ? '«$text»' : c.place, '$c'));
    }
    return out;
  }

  /// The texts, fields and pictures of the screen: what makes a part of the
  /// window not empty.
  List<Rect> _contentRects({Element? except}) {
    final skip = <Element>{if (except != null) ...descendantsOf(except)};
    return [
      for (final e in descendantsOf(element))
        if (!skip.contains(e) && e is RenderObjectElement)
          if (e.renderObject case final RenderBox b
              when (b is RenderParagraph ||
                      b is RenderEditable ||
                      b is RenderImage) &&
                  b.attached &&
                  b.hasSize &&
                  !b.size.isEmpty)
            b.localToGlobal(Offset.zero) & b.size,
    ];
  }

  /// The dividers of the split panes on the screen (`SplitPane`,
  /// `splitDivider.<id>`).
  List<Rect> _dividerRects() => [
    for (final e in descendantsOf(element))
      if (e.widget.key case ValueKey<String>(:final value)
          when value.startsWith('splitDivider.'))
        if (e.findRenderObject() case final RenderBox b
            when b.attached && b.hasSize && !b.size.isEmpty)
          b.localToGlobal(Offset.zero) & b.size,
  ];

  /// The [ScreenRule.emptyStrip] breaches: a journal, a list, a table part or a
  /// report that ends more than [gap] pixels above the next thing under it (or
  /// the bottom of the window), or before the next thing to its right (or the
  /// right edge).
  List<ScreenBreach> stripBreaches({double gap = 40}) {
    final out = <ScreenBreach>[];
    final tables = <(String, Harness)>[
      for (final t in all(DenseTableHarness.kind)) ('таблиця', t),
      for (final t in all(TableSectionGridHarness.kind))
        ('таблична частина «${t.tableName}»', t),
      for (final t in all(ReportTableHarness.kind)) ('звіт', t),
    ];
    final w = window;
    for (final (what, t) in tables) {
      if (!t.exists) continue;
      // The page under a dialog waits: its tables are judged without it.
      if (ModalRoute.of(t.element)?.isCurrent == false) continue;
      final r = t.rect;
      if (r.isEmpty || !r.overlaps(w)) continue;
      final others = [
        ..._contentRects(except: t.element),
        // A table ends at the edge of its split pane, so the dividers count too
        // (the panel of a module beside the fields of a form is a separate
        // place, not a strip of the table, as with the routes of a waybill at
        // 1920).
        ..._dividerRects(),
      ];
      // A table in a dialog or a card ends at the edges of its box, not of the
      // window: the scrim around a dialog and the gap between the cards of a
      // dashboard are not strips of the table (a `Dialog` lays itself out over
      // the whole window and its surface is its first `Material`, so the page
      // under the scrim is not content to the right of the table).
      final box = _holderOf(t.element, r) ?? w;
      var below = box.bottom;
      var right = box.right;
      for (final o in others) {
        if (o.left < r.right - 1 &&
            o.right > r.left + 1 &&
            o.top >= r.bottom - 1) {
          if (o.top < below) below = o.top;
        }
        if (o.top < r.bottom - 1 &&
            o.bottom > r.top + 1 &&
            o.left >= r.right - 1) {
          if (o.left < right) right = o.left;
        }
      }
      final id = t.semanticsIds.firstOrNull ?? what;
      if (below - r.bottom > gap) {
        out.add(
          ScreenBreach(
            ScreenRule.emptyStrip,
            id,
            '$what: порожньо ${(below - r.bottom).round()} px під нею',
          ),
        );
      }
      if (right - r.right > gap) {
        out.add(
          ScreenBreach(
            ScreenRule.emptyStrip,
            id,
            '$what: порожньо ${(right - r.right).round()} px праворуч',
          ),
        );
      }
    }
    return out;
  }

  /// The [ScreenRule.fieldUnreachable] breaches: a field of a form that a click
  /// does not reach. Even scrolled into sight (`Scrollable.ensureVisible` over
  /// every viewport around it), it is still not hit at its middle: it is cut by
  /// the box of a part of the screen (a pane of a fixed height, the window) or
  /// covered by another part. This scrolls the screen, so the run checks it
  /// after the other rules.
  Future<List<ScreenBreach>> reachBreaches() async {
    final out = <ScreenBreach>[];
    // While a dialog is open the page under it waits: only the fields of the
    // dialogs are looked at.
    final dialogs = <Element>{
      for (final e in descendantsOf(element))
        if (e.widget is AppDialog || e.widget is Dialog) ...[
          e,
          ...descendantsOf(e),
        ],
    };
    for (final f in all(FieldHarness.kind)) {
      if (!f.exists) continue;
      if (ModalRoute.of(f.element)?.isCurrent == false) continue;
      if (dialogs.isNotEmpty && !dialogs.contains(f.element)) continue;
      if (f.rect.isEmpty) continue;
      if (_hitAt(f.element, f.rect.center)) continue;
      if (_inScroll(f.element)) {
        // The user scrolls to the row of the field (a `FormUnit`: the fields
        // with their labels and hints, never cut across in a pane of fields
        // that scrolls on its own), not to the box of the field.
        await Scrollable.ensureVisible(
          _ancestorOf<FormUnit>(f.element) ?? f.element,
          alignment: 0.5,
        );
        await tester.pump();
        if (!f.exists || _hitAt(f.element, f.rect.center)) continue;
      }
      final why = _cutAt(f.element, f.rect.center)
          ? 'обрізане межею частини екрана чи вікна'
          : 'закрите іншою частиною екрана';
      out.add(
        ScreenBreach(
          ScreenRule.fieldUnreachable,
          'field:${f.name}',
          '«${f.label}» — $why',
        ),
      );
    }
    return out;
  }

  /// The box that a table at [r] ends in: the nearest card or dialog surface
  /// around [table] that holds more than the table. The card that is the
  /// table's own frame does not count: every table part of a document form sits
  /// in its own `Card`, sized to it (`document_tables.dart`), and bounded by
  /// that card, a table part could never leave a strip. `null` means the
  /// window.
  Rect? _holderOf(Element table, Rect r) {
    Rect? found;
    table.visitAncestorElements((a) {
      final holder = switch (a.widget) {
        Card() => a,
        Dialog() => _surfaceOf(a),
        _ => null,
      };
      final box = holder?.findRenderObject();
      if (box is! RenderBox || !box.attached || !box.hasSize) return true;
      final b = box.localToGlobal(Offset.zero) & box.size;
      // This is the table's own frame, so the strip is judged by the box around
      // it.
      if (b.right <= r.right + 1 && b.bottom <= r.bottom + 1) return true;
      found = b;
      return false;
    });
    return found;
  }

  /// The surface of [dialog]: its first `Material` (the dialog itself
  /// when it has none).
  Element? _surfaceOf(Element? dialog) {
    if (dialog == null) return null;
    Element? found;
    void visit(Element e) {
      if (found != null) return;
      if (e.widget is Material) {
        found = e;
        return;
      }
      e.visitChildren(visit);
    }

    dialog.visitChildren(visit);
    return found ?? dialog;
  }

  /// The nearest ancestor element of [e] whose widget is a [W].
  Element? _ancestorOf<W extends Widget>(Element e) {
    Element? found;
    e.visitAncestorElements((a) {
      if (a.widget is W) {
        found = a;
        return false;
      }
      return true;
    });
    return found;
  }

  bool _hitAt(Element e, Offset at) {
    if (!window.contains(at)) return false;
    final result = HitTestResult();
    tester.binding.hitTestInView(result, at, tester.view.viewId);
    final mine = <RenderObject>{
      for (final x in [e, ...descendantsOf(e)])
        if (x is RenderObjectElement) x.renderObject,
    };
    return result.path.any((h) => mine.contains(h.target));
  }

  /// [e] is inside something that scrolls.
  bool _inScroll(Element e) {
    var found = false;
    e.visitAncestorElements((a) {
      if (a.widget is Scrollable) {
        found = true;
        return false;
      }
      return true;
    });
    return found;
  }

  /// Whether the point [at] of [e] is outside the window or outside one of the
  /// render boxes around [e] (a pane of a fixed height, a viewport).
  bool _cutAt(Element e, Offset at) {
    if (!window.contains(at)) return true;
    if (e is! RenderObjectElement && e.findRenderObject() == null) return false;
    for (RenderObject? o = e.findRenderObject(); o != null; o = o.parent) {
      if (o is RenderBox && o.hasSize && o.attached) {
        final local = o.globalToLocal(at);
        if (!(Offset.zero & o.size).contains(local)) return true;
      }
    }
    return false;
  }

  /// The number of rows of the table part [table] that are wholly in sight: in
  /// the window and in the box of the table (when shown as cards, the cards in
  /// sight). 0 if the table part is not built (no room is left for it).
  int shownRows(String table) {
    for (final g in all(TableSectionGridHarness.kind)) {
      if (!g.exists || g.tableName != table) continue;
      final box = g.rect.intersect(window);
      if (box.isEmpty) return 0;
      var shown = 0;
      for (final r in g.builtRows) {
        final rr = g.row(r).rect;
        if (rr.top >= box.top - 0.5 && rr.bottom <= box.bottom + 0.5) shown++;
      }
      return shown;
    }
    return 0;
  }

  /// The breach of [ScreenRule.tableBudget] of the main table [table] of
  /// [rows] rows, if any.
  List<ScreenBreach> budgetBreaches(String table, int rows) {
    // A table part shown as a matrix (`MatrixGrid`): its rows are the values of
    // `rowsBy`, as many as the rows of the part have.
    if (all(TableSectionGridHarness.kind)
        .every((g) => !g.exists || g.tableName != table)) {
      for (final m in all(MatrixGridHarness.kind)) {
        if (!m.exists) continue;
        final box = m.rect.intersect(window);
        final values = m.rowValues;
        var shown = 0;
        for (final v in values) {
          final r = m.row(v);
          if (!r.exists) continue;
          final rr = r.rect;
          if (rr.top >= box.top - 0.5 && rr.bottom <= box.bottom + 0.5) {
            shown++;
          }
        }
        final need = values.length < tableBudgetRows
            ? values.length
            : tableBudgetRows;
        if (shown >= need) return const [];
        return [
          ScreenBreach(
            ScreenRule.tableBudget,
            'table:$table',
            'видно $shown з ${values.length} рядків матриці (потрібно $need)',
          ),
        ];
      }
    }
    final shown = shownRows(table);
    final need = rows < tableBudgetRows ? rows : tableBudgetRows;
    if (shown >= need) return const [];
    return [
      ScreenBreach(
        ScreenRule.tableBudget,
        'table:$table',
        'видно $shown з $rows рядків (потрібно $need)',
      ),
    ];
  }

  /// The [ScreenRule.coveredHeader] breaches: a button that the shell keeps
  /// above dialogs (`dialog-bug-report-button`, the buttons of the docks over a
  /// dialog) that sits on top of a text, a field or a picture of the top strip
  /// ([_headerBand]) of a dialog as wide as the window.
  List<ScreenBreach> headerBreaches() {
    final w = window;
    final over = [
      for (final e in descendantsOf(element))
        if (e.widget.key == const Key('dialog-bug-report-button'))
          if (e.findRenderObject() case final RenderBox b
              when b.attached && b.hasSize)
            b.localToGlobal(Offset.zero) & b.size,
    ];
    if (over.isEmpty) return const [];
    final out = <ScreenBreach>[];
    for (final e in descendantsOf(element)) {
      if (e.widget is! Dialog) continue;
      final box = e.findRenderObject();
      if (box is! RenderBox || !box.attached || !box.hasSize) continue;
      final r = box.localToGlobal(Offset.zero) & box.size;
      if (r.width < w.width - 1) continue;
      final band = Rect.fromLTRB(r.left, r.top, r.right, r.top + _headerBand);
      for (final c in _contentRectsUnder(e)) {
        if (!c.overlaps(band)) continue;
        for (final b in over) {
          if (b.overlaps(c.deflate(0.5))) {
            out.add(
              ScreenBreach(
                ScreenRule.coveredHeader,
                'dialog-bug-report-button',
                'над шапкою діалогу: ${c.topLeft}',
              ),
            );
          }
        }
      }
    }
    return out;
  }

  /// The height of the top strip of a dialog that fills the window: its
  /// title bar (`DsPage.titleBarHeight`, 48) and its padding.
  static const double _headerBand = 56;

  /// The texts, fields and pictures under [root].
  List<Rect> _contentRectsUnder(Element root) => [
    for (final e in descendantsOf(root))
      if (e is RenderObjectElement)
        if (e.renderObject case final RenderBox b
            when (b is RenderParagraph ||
                    b is RenderEditable ||
                    b is RenderImage) &&
                b.attached &&
                b.hasSize &&
                !b.size.isEmpty)
          b.localToGlobal(Offset.zero) & b.size,
  ];

  /// The [ScreenRule.dialogSubmit] breaches: a `FilledButton` in a dialog
  /// ([Dialog]) outside its `DialogPrimary.slotKey`, that is, a main action
  /// that Ctrl+Enter does not press.
  List<ScreenBreach> dialogBreaches() {
    final out = <ScreenBreach>[];
    void visit(Element e, {required bool inDialog, required bool inSlot}) {
      final w = e.widget;
      final dialog = inDialog || w is Dialog;
      final slot = inSlot || w.key == DialogPrimary.slotKey;
      if (dialog && !slot && w is FilledButton) {
        final label = textsUnder(e).join(' ');
        out.add(
          ScreenBreach(
            ScreenRule.dialogSubmit,
            keyName(w.key) ?? '«$label»',
            'головна кнопка поза DialogPrimary: Ctrl+Enter її не натискає',
          ),
        );
      }
      e.visitChildElements((c) => visit(c, inDialog: dialog, inSlot: slot));
    }

    visit(element, inDialog: false, inSlot: false);
    return out;
  }

  /// The [ScreenRule.semanticsId] breaches: interactive nodes of the window's
  /// semantics tree that no identifier addresses, neither their own nor that of
  /// a surrounding node with no other interactive node under it
  /// (`Semantics(identifier:, container: true)` around a button). Empty while
  /// semantics are off.
  List<ScreenBreach> semanticsBreaches() {
    if (!SemanticsBinding.instance.semanticsEnabled) return const [];
    final out = <ScreenBreach>[];
    final dpr = tester.view.devicePixelRatio;
    bool interactive(SemanticsData d) {
      final f = d.flagsCollection;
      return d.hasAction(SemanticsAction.tap) ||
          f.isTextField ||
          f.isButton ||
          f.isLink ||
          f.isSlider;
    }

    // The interactive nodes under each node, itself included.
    final under = <SemanticsNode, int>{};
    int count(SemanticsNode node) {
      var n = interactive(node.getSemanticsData()) ? 1 : 0;
      node.visitChildren((c) {
        n += count(c);
        return true;
      });
      return under[node] = n;
    }

    bool addressed(SemanticsNode node) {
      for (SemanticsNode? n = node; n != null; n = n.parent) {
        if ((under[n] ?? 0) > 1) return false;
        if (n.getSemanticsData().identifier.isNotEmpty) return true;
      }
      return false;
    }

    void visit(SemanticsNode node) {
      final d = node.getSemanticsData();
      if (interactive(d) && !addressed(node)) {
        var rect = node.rect;
        for (SemanticsNode? n = node; n != null; n = n.parent) {
          if (n.transform case final t?) {
            rect = MatrixUtils.transformRect(t, rect);
          }
        }
        final f = d.flagsCollection;
        final what = [
          d.label,
          d.tooltip,
          d.value,
        ].firstWhere((s) => s.isNotEmpty, orElse: () => '').split('\n').first;
        final kind = f.isTextField
            ? 'поле'
            : f.isButton
            ? 'кнопка'
            : 'вузол з дією';
        out.add(
          ScreenBreach(
            ScreenRule.semanticsId,
            what.isEmpty ? '(без підпису)' : '«$what»',
            '$kind у (${(rect.left / dpr).round()}, '
            '${(rect.top / dpr).round()})',
          ),
        );
      }
      node.visitChildren((c) {
        visit(c);
        return true;
      });
    }

    for (final view in tester.binding.renderViews) {
      final root = view.owner?.semanticsOwner?.rootSemanticsNode;
      if (root == null) continue;
      count(root);
      visit(root);
    }
    return out;
  }

  /// All breaches of all rules on the screen; [ScreenRule.tableBudget] is
  /// checked only where the screen has a [mainTable] of [mainRows] rows (a
  /// document, a card), on a window of 1280×700. [ScreenRule.fieldUnreachable]
  /// scrolls the screen, so it is checked last.
  Future<List<ScreenBreach>> breaches({
    String? mainTable,
    int mainRows = 0,
  }) async => [
    ...cutBreaches(),
    ...stripBreaches(),
    if (mainTable != null) ...budgetBreaches(mainTable, mainRows),
    ...headerBreaches(),
    ...dialogBreaches(),
    ...semanticsBreaches(),
    ...await reachBreaches(),
  ];
}
