// The base of the harness library: a harness is a WidgetTester plus a lazily
// evaluated root Finder. Getters re-query the tree on every access; nothing is
// cached. Lookups fail with a message that names what was looked for, how, and
// under which harness.
import 'dart:ui' show Tristate;

import 'package:flutter/gestures.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
// The `Tooltip` of the app: `find.byTooltip` knows the tooltip of Flutter's own
// Material, but for that of `material_ui` it finds only the tooltips in the
// semantics tree, not those kept out of it (`excludeFromSemantics`).
import 'package:material_ui/material_ui.dart'
    show MaterialInkController, Tooltip;
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import 'keyboard.dart';

/// The mouse of the current test: one pointer of kind mouse, added at the
/// first [Harness.hover] or [Harness.click] and removed when the test ends.
/// Hover and click share it, so the click lands where the hover left it.
abstract final class HarnessMouse {
  static TestGesture? _mouse;

  static Future<TestGesture> of(WidgetTester tester) async {
    final known = _mouse;
    if (known != null) return known;
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    _mouse = mouse;
    addTearDown(() async {
      _mouse = null;
      await mouse.removePointer();
    });
    return mouse;
  }
}

/// The finger used in tests.
///
/// Every tap of `WidgetTester` is a touch. Desktop tests tap too and stay in
/// the mouse-and-keyboard mode, because in a test a touch does not switch the
/// input mode of the app (`InputModeScope.fingersSwitchMode` is off,
/// `test/flutter_test_config.dart`, `integration_test/support/live_app.dart`).
/// [press] is a user's finger: during its gesture, finger presses switch the
/// app to the touch mode, as on a phone ([Harness.touch],
/// [Harness.touchAndHold]). The mouse ([Harness.hover], [Harness.click])
/// switches it back.
abstract final class HarnessFinger {
  /// Runs [gesture] (taps with the default touch of the tester) as a user's
  /// finger.
  static Future<void> press(Future<void> Function() gesture) async {
    final before = InputModeScope.fingersSwitchMode;
    InputModeScope.fingersSwitchMode = true;
    try {
      await gesture();
    } finally {
      InputModeScope.fingersSwitchMode = before;
    }
  }
}

/// A failed harness lookup or action. A [TestFailure], so the test output
/// shows the message without a stack of framework frames.
class HarnessFailure extends TestFailure {
  HarnessFailure(super.message);
}

/// Creates a harness of type [T] for one root.
typedef HarnessFactory<T extends Harness> = T Function(
  WidgetTester tester,
  Finder root,
  String description,
);

/// What a harness class wraps: its name in messages, how its root widget is
/// recognised and how the harness is made. Every harness class has one as
/// `static const kind` (or `static final kind` for generic predicates);
/// lookups take it: `form.first(ButtonHarness.kind)`.
class HarnessKind<T extends Harness> {
  const HarnessKind(this.name, this.matches, this.create);

  /// Ukrainian name of the component in failure messages («кнопка»).
  final String name;

  /// Whether a widget is the root of this component.
  final bool Function(Widget widget) matches;
  final HarnessFactory<T> create;

  Finder get _finder => find.byWidgetPredicate(matches, description: '«$name»');
}

/// A finder whose elements are computed by a function: re-evaluated on every
/// `evaluate()`, without walking the whole tree. The building block of
/// positional lookups (a row of a grid, a cell of a row).
class ComputedFinder extends Finder {
  ComputedFinder(this._compute, this._description) : super(skipOffstage: false);

  final Iterable<Element> Function() _compute;
  final String _description;

  @override
  String get description => _description;

  @override
  Iterable<Element> get allCandidates => const [];

  @override
  Iterable<Element> findInCandidates(Iterable<Element> candidates) =>
      _compute();
}

/// The first element of [finder]; empty (not a `StateError` like
/// `Finder.first`) when there is none.
Finder firstOf(Finder finder) => ComputedFinder(
  () => finder.evaluate().take(1),
  '${finder.describeMatch(Plurality.one)} (перший)',
);

/// The last element of [finder], or none.
Finder lastOf(Finder finder) => ComputedFinder(() {
  final all = finder.evaluate();
  return all.isEmpty ? const [] : [all.last];
}, '${finder.describeMatch(Plurality.one)} (останній)');

/// The [index]-th element of [finder], or none.
Finder nthOf(Finder finder, int index) => ComputedFinder(
  () => finder.evaluate().skip(index).take(1),
  '${finder.describeMatch(Plurality.one)} (№${index + 1})',
);

/// [text] on one line, at most 40 characters: a name in a layout.
String _shortText(String text) {
  final line = text.replaceAll(RegExp(r'\s+'), ' ').trim();
  return line.length <= 40 ? line : '${line.substring(0, 40)}…';
}

/// An identity hash in a description (`#1a2b3`).
final _identityHash = RegExp(r'#[0-9a-f]{5}\b');

/// The finder of exactly [element] (while it is mounted).
Finder elementFinder(Element element, String description) =>
    ComputedFinder(() => element.mounted ? [element] : const [], description);

/// Elements under [root] in tree order, [root] excluded. Offstage subtrees
/// (`Offstage(offstage: true)`, inactive routes) are skipped like
/// `find.*` does by default.
Iterable<Element> descendantsOf(Element root, {bool skipOffstage = true}) {
  final out = <Element>[];
  void visit(Element e) {
    out.add(e);
    if (skipOffstage) {
      e.debugVisitOnstageChildren(visit);
    } else {
      e.visitChildren(visit);
    }
  }

  if (skipOffstage) {
    root.debugVisitOnstageChildren(visit);
  } else {
    root.visitChildren(visit);
  }
  return out;
}

/// The direct child elements of [parent].
List<Element> childrenOf(Element parent) {
  final out = <Element>[];
  parent.visitChildren(out.add);
  return out;
}

/// The text a user reads under [root], in tree order: `Text` (and `Text.rich`),
/// `RichText` not built by a `Text`, and the value of every `EditableText`.
/// Icons (which are text too) are skipped.
List<String> textsUnder(Element root, {bool includeRoot = true}) {
  final out = <String>[];
  void visit(Element e) {
    final w = e.widget;
    if (w is Icon || w is ImageIcon) return;
    if (w is Text) {
      final t = w.data ?? w.textSpan?.toPlainText() ?? '';
      if (t.isNotEmpty) out.add(t);
      return;
    }
    if (w is EditableText) {
      out.add(w.controller.text);
      return;
    }
    if (w is RichText) {
      final t = w.text.toPlainText();
      if (t.isNotEmpty) out.add(t);
      return;
    }
    e.debugVisitOnstageChildren(visit);
  }

  if (includeRoot) {
    visit(root);
  } else {
    root.debugVisitOnstageChildren(visit);
  }
  return out;
}

/// Shortens a list of found texts for a failure message.
String shortList(Iterable<String> items, {int max = 25}) {
  final list = items.toList();
  final shown = list.take(max).map((t) => '«$t»').join(', ');
  return list.length > max ? '$shown … (ще ${list.length - max})' : shown;
}

final _hints = Expando<String Function()>('harness hints');

/// Sets the hint a «не знайдено» failure of [finder] appends (what there
/// is instead), for a lookup written in a harness class.
void setAbsentHint(Finder finder, String Function() hint) =>
    _hints[finder] = hint;

/// The base of every harness: a [tester] and a [root] finder.
///
/// * Lookups scoped to the root: [first], [all], [at], [byKey], [byId] (the
///   semantics identifier), [where], [maybe], [count], [has]; the raw [inside]
///   / [keyed] / [idFinder] are for writing harness classes, never for tests.
/// * State instead of finder matchers: [exists], [isVisible], [isEnabled],
///   [hasFocus], [text], [texts], [size], [rect], [countText], [hasText].
/// * Actions settle the frame (`pumpAndSettle`) before they return: [tap],
///   [doubleTap], [rightClick], [rightPress], [ctrlClick], [longPress],
///   [focus], keyboard [press], [ctrl], [shift], [alt], [chord], [typeText],
///   [typeKeys].
abstract class Harness {
  Harness(this.tester, this.root, this.description);

  final WidgetTester tester;

  /// The component's root: re-evaluated on every access.
  final Finder root;

  /// How the harness was found, for failure messages («кнопка за ключем
  /// [<'doc-save'>] під «форма документа»»).
  final String description;

  /// The whole screen: dialogs, menus and snack bars live in the overlay,
  /// outside of any page harness (look them up there on purpose).
  ScreenHarness get screen => ScreenHarness(tester);

  /// The test keyboard: keys go to the focused widget.
  HarnessKeyboard get keys => HarnessKeyboard(tester);

  // ---- element access ---------------------------------------------------

  /// The root element; fails with [description] when it is not there.
  Element get element {
    final found = root.evaluate();
    if (found.isEmpty) {
      throw HarnessFailure('Не знайдено $description.${absentHint()}');
    }
    return found.first;
  }

  /// A hint appended to «не знайдено»: what there is instead (set by the
  /// lookup that made the harness).
  String absentHint() {
    final hint = _hints[root];
    if (hint == null) return '';
    try {
      final text = hint();
      return text.isEmpty ? '' : ' $text';
    } on Object {
      return '';
    }
  }

  /// The root widget as [W].
  W widgetAs<W extends Widget>() {
    final w = element.widget;
    if (w is! W) {
      throw HarnessFailure(
        '$description: очікувався віджет $W, а знайдено ${w.runtimeType}.',
      );
    }
    return w;
  }

  /// The state of the root (a stateful component) as [S].
  S stateAs<S extends State>() {
    final e = element;
    if (e is StatefulElement && e.state is S) return e.state as S;
    // The state may sit right under a wrapper widget.
    for (final d in descendantsOf(e)) {
      if (d is StatefulElement && d.state is S) return d.state as S;
    }
    throw HarnessFailure('$description: немає стану $S.');
  }

  /// [matching] under the root (for writing harness classes).
  Finder inside(Finder matching) =>
      find.descendant(of: root, matching: matching);

  /// The widget with [key] under the root (for writing harness classes).
  Finder keyed(Key key) => inside(find.byKey(key));

  // ---- typed lookups ------------------------------------------------------

  /// A child harness of [kind] at [finder]; [how] says how it was found
  /// («за ключем …», «№2»). Use it in harness classes for a part with its
  /// own finder.
  T child<T extends Harness>(HarnessKind<T> kind, Finder finder, String how) {
    final own = '«${kind.name}» $how';
    final made = kind.create(
      tester,
      finder,
      this is ScreenHarness ? own : '$own під $description',
    );
    _hints[finder] = () => _lookupHint(kind);
    return made;
  }

  String _lookupHint(HarnessKind kind) {
    if (!exists) return '(Немає й $description.${absentHint()})';
    final present = inside(kind._finder).evaluate().toList();
    if (present.isEmpty) return '(Тут немає жодного «${kind.name}».)';
    final keys = [
      for (final e in present)
        if (e.widget.key case final k?) '$k',
    ];
    return '(Тут є «${kind.name}»: ${present.length}'
        '${keys.isEmpty ? '' : ', ключі: ${shortList(keys, max: 12)}'}.)';
  }

  T _make<T extends Harness>(HarnessKind<T> kind, Finder finder, String how) =>
      child(kind, finder, how);

  /// The first [kind] under the root.
  T first<T extends Harness>(HarnessKind<T> kind) =>
      _make(kind, firstOf(inside(kind._finder)), '(перший)');

  /// The last [kind] under the root.
  T last<T extends Harness>(HarnessKind<T> kind) =>
      _make(kind, lastOf(inside(kind._finder)), '(останній)');

  /// The [index]-th (from 0) [kind] under the root, in tree order.
  T at<T extends Harness>(HarnessKind<T> kind, int index) =>
      _make(kind, nthOf(inside(kind._finder), index), '№${index + 1}');

  /// Every [kind] under the root, in tree order (each re-queried by its
  /// position).
  List<T> all<T extends Harness>(HarnessKind<T> kind) {
    final n = inside(kind._finder).evaluate().length;
    return [for (var i = 0; i < n; i++) at(kind, i)];
  }

  /// How many [kind] there are under the root.
  int count<T extends Harness>(HarnessKind<T> kind) =>
      inside(kind._finder).evaluate().length;

  /// Whether there is any [kind] under the root.
  bool has<T extends Harness>(HarnessKind<T> kind) => count(kind) > 0;

  /// The [kind] whose root has [key], or which holds or wraps the widget with
  /// [key] (a key passed to a design-system component ends up on the Material
  /// widget it builds: the `Dialog` of `AppDialog`, the button of
  /// `DangerButton`).
  T byKey<T extends Harness>(HarnessKind<T> kind, Key key) {
    final keyedFinder = inside(find.byKey(key));
    final finder = ComputedFinder(
      () => _componentAt(kind, keyedFinder.evaluate()),
      '«${kind.name}» за ключем $key',
    );
    final made = _make(kind, finder, 'за ключем $key');
    setAbsentHint(finder, () {
      if (!exists) return '(Немає й $description.${absentHint()})';
      final hits = keyedFinder.evaluate();
      if (hits.isEmpty) {
        return '(Віджета з ключем $key тут немає. ${_lookupHint(kind)})';
      }
      return '(З ключем $key тут ${hits.first.widget.runtimeType}, '
          'а не «${kind.name}».)';
    });
    return made;
  }

  /// How far above a keyed widget its design-system component may be
  /// (`GenerateButton` → `BusyButton` → `Semantics` → `FilledButton`; a
  /// screen's dialog → `AppDialog` → the node `dialog:<key>` → its motion
  /// (`DialogTransition`: a fade, a scale and a slide) → … → `Dialog`,
  /// which takes the key of the `AppDialog`).
  static const _keyOwnerDepth = 16;

  /// The [kind] at the first of [hits]: the hit itself, the first [kind]
  /// inside it (a key or an identifier on a wrapper) or the [kind] a few
  /// levels above it (a key on the Material widget a component builds, the
  /// `Semantics` a component puts under itself).
  List<Element> _componentAt(HarnessKind kind, Iterable<Element> hits) {
    if (hits.isEmpty) return const [];
    final hit = hits.first;
    if (kind.matches(hit.widget)) return [hit];
    for (final d in descendantsOf(hit)) {
      if (kind.matches(d.widget)) return [d];
    }
    Element? around;
    var depth = 0;
    hit.visitAncestorElements((a) {
      if (kind.matches(a.widget)) {
        around = a;
        return false;
      }
      return ++depth < _keyOwnerDepth;
    });
    return around == null ? const [] : [around!];
  }

  /// The elements under the root whose semantics node has the identifier [id]
  /// (`field:counterparty`, `action:post`, `grid:journal`); none while
  /// semantics are off (`testWidgets` turns them on by default). For writing
  /// harness classes, like [inside].
  Finder idFinder(String id) {
    final ids = inside(find.bySemanticsIdentifier(id));
    return ComputedFinder(
      () => SemanticsBinding.instance.semanticsEnabled
          ? ids.evaluate()
          : const <Element>[],
      'вузол семантики «$id»',
    );
  }

  /// Whether the semantics tree under the root has the identifier [id].
  bool hasId(String id) => idFinder(id).evaluate().isNotEmpty;

  /// The semantics identifiers under the component (itself included), in
  /// tree order; offstage parts (a page under the current one) are left
  /// out. Empty while semantics are off.
  List<String> get semanticsIds {
    if (!SemanticsBinding.instance.semanticsEnabled || !exists) return const [];
    return [
      for (final e in [element, ...descendantsOf(element)])
        if (e is RenderObjectElement)
          if (e.renderObject.debugSemantics?.identifier case final id?
              when id.isNotEmpty)
            id,
    ];
  }

  /// The text of node [id] of the semantics tree: its tooltip, label and value,
  /// one per line. This is what a script reads from the page at that address
  /// (`text()` of the Playwright harness) and what a screen reader says. A
  /// figure `status:totals.vat` reads as its caption and value: «ПДВ\n200,00».
  /// A text field reads as its label only.
  String semanticsTextOf(String id) {
    final found = idFinder(id).evaluate();
    if (found.isEmpty) {
      throw HarnessFailure(
        'Немає вузла семантики «$id» під $description. '
        'Є: ${shortList(semanticsIds)}.',
      );
    }
    final data = found.first.renderObject?.debugSemantics?.getSemanticsData();
    if (data == null) return '';
    // The value of a text field is not included: the browser keeps it in the
    // input, which it fills only while the field is being edited, so a
    // read-only field (`SelectableText`) is an empty `<textarea>` on the page.
    final field = data.flagsCollection.isTextField;
    // The browser puts a tooltip before the label: «Розшифрувати\n10».
    return [
      if (data.tooltip.isNotEmpty) data.tooltip,
      if (data.label.isNotEmpty) data.label,
      if (!field && data.value.isNotEmpty) data.value,
    ].join('\n');
  }

  /// The positions in the window, in logical pixels, of the empty leaves of the
  /// semantics tree of the whole window: no identifier, label, value, hint,
  /// tooltip, action or flag. On the web such a leaf is an element of the page
  /// that catches the pointer (Flutter 3.47 gives it `pointer-events: auto`):
  /// one over a whole page (an always shown empty layer of an `OverlayPortal`)
  /// makes every button under it look covered to a script, and a screen reader
  /// that reads the page by position finds nothing there. Empty while semantics
  /// are off.
  List<Rect> get emptySemanticsLeaves {
    if (!SemanticsBinding.instance.semanticsEnabled) return const [];
    final dpr = tester.view.devicePixelRatio;
    final found = <Rect>[];
    void visit(SemanticsNode node) {
      final data = node.getSemanticsData();
      if (node.childrenCount == 0 &&
          node.parent != null &&
          data.identifier.isEmpty &&
          data.label.isEmpty &&
          data.value.isEmpty &&
          data.hint.isEmpty &&
          data.tooltip.isEmpty &&
          data.actions == 0 &&
          data.flagsCollection.toStrings().isEmpty) {
        var rect = node.rect;
        for (SemanticsNode? n = node; n != null; n = n.parent) {
          if (n.transform case final t?) {
            rect = MatrixUtils.transformRect(t, rect);
          }
        }
        found.add(
          Rect.fromLTRB(
            rect.left / dpr,
            rect.top / dpr,
            rect.right / dpr,
            rect.bottom / dpr,
          ),
        );
      }
      node.visitChildren((child) {
        visit(child);
        return true;
      });
    }

    for (final view in tester.binding.renderViews) {
      final root = view.owner?.semanticsOwner?.rootSemanticsNode;
      if (root != null) visit(root);
    }
    return found;
  }

  /// The identifier of the node with the keyboard focus: the focused node of
  /// the semantics tree or the nearest node with an identifier above it, which
  /// is what `focusId()` of the Playwright harness reads on the page
  /// (`document.activeElement`). `null` if the focus is on a node with no
  /// identifier around it (or nowhere).
  String? get focusedSemanticsId {
    if (!SemanticsBinding.instance.semanticsEnabled) return null;
    SemanticsNode? focused;
    bool visit(SemanticsNode node) {
      if (node.getSemanticsData().flagsCollection.isFocused ==
          Tristate.isTrue) {
        focused = node;
      }
      node.visitChildren(visit);
      return true;
    }

    for (final view in tester.binding.renderViews) {
      final root = view.owner?.semanticsOwner?.rootSemanticsNode;
      if (root != null) visit(root);
    }
    for (SemanticsNode? n = focused; n != null; n = n.parent) {
      final id = n.getSemanticsData().identifier;
      if (id.isNotEmpty) return id;
    }
    return null;
  }

  /// What determines the role on the page of node [id] of the semantics tree:
  /// its actions, its flags and whether it has a label. When the shape of a
  /// node changes, the web engine of Flutter 3.47 gives it a new element, which
  /// keeps neither its identifier nor its label (`SemanticsFocusKeeper`).
  String semanticsShapeOf(String id) {
    final found = idFinder(id).evaluate();
    if (found.isEmpty) {
      throw HarnessFailure(
        'Немає вузла семантики «$id» під $description. '
        'Є: ${shortList(semanticsIds)}.',
      );
    }
    final data = found.first.renderObject?.debugSemantics?.getSemanticsData();
    if (data == null) return '';
    return 'actions=${data.actions} flags=${data.flagsCollection.toStrings()} '
        'label=${data.label.isNotEmpty}';
  }

  /// Whether node [id] of the semantics tree is a button, which is the role of
  /// its element on the page. A node that changes its role becomes a new
  /// element there, and the web engine of Flutter 3.47 drops the identifier of
  /// that element (`SemanticsFocusKeeper`).
  bool semanticsIsButton(String id) {
    final found = idFinder(id).evaluate();
    if (found.isEmpty) {
      throw HarnessFailure(
        'Немає вузла семантики «$id» під $description. '
        'Є: ${shortList(semanticsIds)}.',
      );
    }
    final data = found.first.renderObject?.debugSemantics?.getSemanticsData();
    return data?.flagsCollection.isButton ?? false;
  }

  /// The [kind] whose semantics identifier is [id]: the locator shared by
  /// widget tests, `integration_test` and Playwright. [fallback] finds it
  /// without semantics (by type, key or `meta.name`) and is used when nothing
  /// has the identifier.
  T byId<T extends Harness>(
    HarnessKind<T> kind,
    String id, {
    Finder? fallback,
  }) {
    final ids = idFinder(id);
    final finder = ComputedFinder(() {
      final found = _componentAt(kind, ids.evaluate());
      if (found.isNotEmpty || fallback == null) return found;
      return fallback.evaluate().take(1);
    }, '«${kind.name}» за ідентифікатором «$id»');
    final made = _make(kind, finder, 'за ідентифікатором «$id»');
    setAbsentHint(finder, () {
      if (!exists) return '(Немає й $description.${absentHint()})';
      final present = [
        if (SemanticsBinding.instance.semanticsEnabled)
          for (final e in inside(
            find.bySemanticsIdentifier(
              RegExp('^${RegExp.escape(id.split(':').first)}:'),
            ),
          ).evaluate())
            ?e.renderObject?.debugSemantics?.identifier,
      ];
      return present.isEmpty
          ? '(Ідентифікатора «$id» тут немає. ${_lookupHint(kind)})'
          : '(Ідентифікатора «$id» тут немає; є: ${shortList(present)}.)';
    });
    return made;
  }

  /// The first [kind] under the root for which [test] holds. [what]
  /// describes the condition in a failure message.
  T where<T extends Harness>(
    HarnessKind<T> kind,
    bool Function(T harness) test, {
    String what = 'з умовою',
  }) {
    final candidates = inside(kind._finder);
    final finder = ComputedFinder(() {
      for (final e in candidates.evaluate()) {
        final h = kind.create(tester, elementFinder(e, kind.name), kind.name);
        if (test(h)) return [e];
      }
      return const [];
    }, '«${kind.name}» $what');
    return _make(kind, finder, what);
  }

  /// [first] when there is one, otherwise `null`.
  T? maybe<T extends Harness>(HarnessKind<T> kind) =>
      has(kind) ? first(kind) : null;

  /// Fails unless there is exactly one [kind] under the root; returns it.
  T single<T extends Harness>(HarnessKind<T> kind) {
    final n = count(kind);
    if (n != 1) {
      throw HarnessFailure(
        'Очікувався один «${kind.name}» під $description, а знайдено $n.',
      );
    }
    return first(kind);
  }

  // ---- state ------------------------------------------------------------

  /// Whether the component is in the tree (onstage).
  bool get exists => root.evaluate().isNotEmpty;

  /// Whether the user can reach it: in the tree and hit by a tap at its
  /// center (not under a dialog barrier, not clipped away).
  bool get isVisible => exists && root.hitTestable().evaluate().isNotEmpty;

  /// Whether the component accepts input; harnesses of controls override
  /// it (a button without `onPressed`, a read-only field).
  bool get isEnabled => exists;

  /// Whether the keyboard focus is inside the component.
  bool get hasFocus {
    final focused = FocusManager.instance.primaryFocus?.context;
    if (focused == null || !exists) return false;
    final target = element;
    if (identical(focused, target)) return true;
    var inside = false;
    (focused as Element).visitAncestorElements((a) {
      if (identical(a, target)) {
        inside = true;
        return false;
      }
      return true;
    });
    return inside;
  }

  /// Every piece of text under the component, in tree order.
  List<String> get texts => textsUnder(element);

  /// The text of the component: its [texts] joined with a space.
  String get text => texts.join(' ');

  /// The messages of the tooltips under the component, in tree order, including
  /// those kept out of the semantics tree (the «Інші дії» of «⋮»).
  List<String> get tooltipMessages => [
    for (final e in [element, ...descendantsOf(element)])
      if (e.widget case final Tooltip t)
        if ((t.message ?? t.richMessage?.toPlainText() ?? '') case final m
            when m.isNotEmpty)
          m,
  ];

  /// The style of the first text of the component (a struck-through
  /// deleted row, a bold total).
  TextStyle? get textStyle {
    for (final e in [element, ...descendantsOf(element)]) {
      final w = e.widget;
      if (w is Text) {
        final inherited = e.getInheritedWidgetOfExactType<DefaultTextStyle>();
        return (inherited?.style ?? const TextStyle()).merge(w.style);
      }
      if (w is RichText) return w.text.style;
    }
    return null;
  }

  /// The rectangles (in the window) of every widget under the component that
  /// has a value key or a semantics identifier, keyed by `[<'key'>]` or
  /// `id:<identifier>`, and of every text, keyed by `text:<text>` (`input:` for
  /// a text field); a repeated name gets `#2`, `#3` … in tree order. A layout
  /// test compares them between themes (`theme_layout_test.dart`): they do not
  /// depend on colours or fonts.
  Map<String, Rect> get layout {
    final out = <String, Rect>{};
    void add(String name, Element e) {
      final box = e.findRenderObject();
      if (box is! RenderBox || !box.attached || !box.hasSize) return;
      var key = name;
      for (var n = 2; out.containsKey(key); n++) {
        key = '$name#$n';
      }
      out[key] = box.localToGlobal(Offset.zero) & box.size;
    }

    for (final e in [element, ...descendantsOf(element)]) {
      // A key whose text has an identity hash (`#1a2b3`) differs from run to
      // run, so a layout cannot be compared by it.
      if (e.widget.key case final ValueKey<Object?> k
          when !_identityHash.hasMatch('$k')) {
        add('$k', e);
      }
      if (e is RenderObjectElement) {
        if (e.renderObject.debugSemantics?.identifier case final id?
            when id.isNotEmpty) {
          add('id:$id', e);
        }
      }
      // The position of a text shows what the paddings around it are.
      switch (e.widget) {
        case RichText(:final text):
          add('text:${_shortText(text.toPlainText())}', e);
        case EditableText(:final controller):
          add('input:${_shortText(controller.text)}', e);
      }
    }
    return out;
  }

  Size get size => tester.getSize(root);
  Rect get rect => tester.getRect(root);
  Offset get center => tester.getCenter(root);

  /// What the Material that holds the ink of the component paints now: the
  /// fills under it (the hover, press and focus of its InkWells, a Material
  /// ripple (a circle) and what the component itself fills) as
  /// `(shape, colour)`, with transparent ones left out. A change in it after
  /// [hover] or under a held [click] is a change the eye sees («Наведення»).
  /// Text and icons are not included.
  List<({String shape, Color color})> get inkFills {
    RenderObject? holder = element.renderObject;
    while (holder != null && holder is! MaterialInkController) {
      holder = holder.parent;
    }
    final target = holder ?? element.renderObject!;
    final canvas = TestRecordingCanvas();
    final context = TestRecordingPaintingContext(canvas);
    target.paint(context, Offset.zero);
    context.dispose();
    const shapes = {
      #drawRect: 'rect',
      #drawRRect: 'rrect',
      #drawDRRect: 'rrect',
      #drawPath: 'path',
      #drawCircle: 'circle',
      #drawOval: 'oval',
      #drawPaint: 'paint',
    };
    return [
      for (final call in canvas.invocations)
        if (shapes[call.invocation.memberName] case final shape?)
          for (final paint
              in call.invocation.positionalArguments.whereType<Paint>())
            if (paint.style == PaintingStyle.fill && paint.color.a > 0)
              (shape: shape, color: paint.color),
    ];
  }

  /// How many `Text` / `EditableText` under the component show exactly
  /// [value] (what `find.text` counts).
  int countText(String value) =>
      inside(find.text(value)).evaluate().length + (_rootIsText(value) ? 1 : 0);

  bool _rootIsText(String value) {
    final found = root.evaluate();
    if (found.isEmpty) return false;
    final w = found.first.widget;
    return (w is Text && (w.data ?? w.textSpan?.toPlainText()) == value) ||
        (w is EditableText && w.controller.text == value);
  }

  /// Whether the component shows [value] (at least once).
  bool hasText(String value) => countText(value) > 0;

  /// How many texts under the component contain [part].
  int countTextContaining(String part) =>
      inside(find.textContaining(part)).evaluate().length;

  bool hasTextContaining(String part) => countTextContaining(part) > 0;

  /// How many tooltips with exactly [message] there are under the
  /// component (a tooltip is there before it shows).
  int countTooltip(String message) =>
      inside(tooltipFinder(message)).evaluate().length;

  bool hasTooltip(String message) => countTooltip(message) > 0;

  // ---- actions ------------------------------------------------------------

  /// Lets the frame settle (animations, futures of fake RPC).
  Future<void> settle() => HarnessSettle.run(tester);

  /// One frame, optionally after [duration] (debounced search: 600 ms).
  Future<void> pump([Duration? duration]) => tester.pump(duration);

  /// Taps the center of the component. The input mode of the app does not
  /// change ([HarnessFinger]): desktop tests tap too.
  Future<void> tap() async {
    _requireExists('натиснути');
    await tester.tap(root);
    await settle();
  }

  /// A tap as a page in a browser with the semantics tree on receives it (a
  /// screen reader, `?semantics=1` of the driver): the web engine turns a click
  /// on the element of a node with the action «tap» into that action and drops
  /// the pointer events of the click (its `ClickDebouncer`), so a press handled
  /// by a `Listener` there never arrives. The element is that of the deepest
  /// node under the center of the component ([_pageTappableAt]); a node without
  /// a tap gets the pointer, as with [tap]. If a gesture with no tap of the
  /// primary button (the menu of the right one) is left in the semantics tree,
  /// a cell of a table part gets a «tap» that does nothing: a click on
  /// «Кількість» keeps the cursor on «Номенклатура».
  Future<void> pageTap() async {
    _requireExists('натиснути');
    final node = _pageTappableAt(center);
    if (node != null) {
      node.owner!.performAction(node.id, SemanticsAction.tap);
      await settle();
      return;
    }
    await tester.tap(root);
    await settle();
  }

  /// The deepest node of the semantics tree whose rectangle contains [point]
  /// (global, logical pixels), that is, the element of the page that a click
  /// there lands on, when the web turns that click into its «tap»: it has the
  /// action, is not disabled and is not a text field (whose input takes the
  /// pointer). `null` if the click belongs to the pointer or semantics are off.
  SemanticsNode? _pageTappableAt(Offset point) {
    if (!SemanticsBinding.instance.semanticsEnabled) return null;
    SemanticsNode? deepest;
    void visit(SemanticsNode node, Matrix4 parent, Offset at) {
      final transform = node.transform;
      final to = transform == null ? parent : parent.multiplied(transform);
      if (node.isInvisible ||
          !MatrixUtils.transformRect(to, node.rect).contains(at)) {
        return;
      }
      deepest = node;
      node.visitChildren((child) {
        visit(child, to, at);
        return true;
      });
    }

    for (final view in tester.binding.renderViews) {
      final root = view.owner?.semanticsOwner?.rootSemanticsNode;
      // The tree is in the pixels of the device.
      if (root != null) {
        visit(
          root,
          Matrix4.identity(),
          point * view.flutterView.devicePixelRatio,
        );
      }
    }
    final data = deepest?.getSemanticsData();
    if (data == null ||
        !data.hasAction(SemanticsAction.tap) ||
        data.flagsCollection.isTextField ||
        data.flagsCollection.isEnabled == Tristate.isFalse) {
      return null;
    }
    return deepest;
  }

  /// A tap with Shift held (Shift+click: the next key of a sort).
  Future<void> shiftTap() async {
    _requireExists('натиснути з Shift');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.tap(root);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await settle();
  }

  /// Taps without waiting for the frame to settle: a tap decided after the
  /// double-click delay is still pending when the next key arrives.
  Future<void> tapWithoutSettle() async {
    _requireExists('натиснути');
    await tester.tap(root);
  }

  /// Two taps within the double-tap time.
  Future<void> doubleTap() async {
    _requireExists('двічі натиснути');
    await tester.tap(root);
    await tester.pump(kDoubleTapMinTime);
    await tester.tap(root);
    await settle();
  }

  /// The secondary (right) button.
  Future<void> rightClick() async {
    _requireExists('натиснути правою кнопкою');
    await tester.tap(root, buttons: kSecondaryButton);
    await settle();
  }

  /// Presses the right mouse button on the center, holds it while [whileHeld]
  /// runs, then releases it, to see what the press alone opens (a menu of a
  /// desktop program opens on press, `MenuClick`). It uses its own mouse,
  /// separate from that of [click].
  Future<void> rightPress(Future<void> Function() whileHeld) async {
    _requireExists('натиснути правою кнопкою миші');
    final at = center;
    final mouse = TestGesture(
      dispatcher: tester.sendEventToBinding,
      pointer: _rightMousePointer++,
      kind: PointerDeviceKind.mouse,
      device: _rightMouseDevice,
      buttons: kSecondaryButton,
    );
    await mouse.addPointer(location: at);
    await mouse.down(at);
    await settle();
    try {
      await whileHeld();
    } finally {
      await mouse.up();
      await mouse.removePointer();
      await settle();
    }
  }

  static const _rightMouseDevice = 41;
  static int _rightMousePointer = 4100;

  /// A click with the test mouse while Ctrl is held: on a Mac, the right click
  /// of a one-button mouse (`MenuClick`).
  Future<void> ctrlClick() async {
    _requireExists('клацнути мишею з Ctrl');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await click();
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await settle();
  }

  Future<void> longPress() async {
    _requireExists('натиснути й утримати');
    await tester.longPress(root);
    await settle();
  }

  /// A finger taps the center of the component: the app switches to the touch
  /// mode (`InputModeScope`) on the press, before the tap is handled, as on a
  /// phone ([HarnessFinger]).
  Future<void> touch() async {
    _requireExists('торкнутися');
    await HarnessFinger.press(() => tester.tap(root));
    await settle();
  }

  /// A finger holds the center of the component (a long press): the app
  /// switches to the touch mode, then does what a long press does there.
  ///
  /// The hold is pumped frame by frame, as a browser gives it: the layout takes
  /// the mode of the press at `InputModeScope.handOver` (300 ms), before the
  /// long press (500 ms), and what that frame rebuilds happens under the
  /// finger. With one pump of the whole hold (`tester.longPress`), the timer of
  /// the long press fires before that frame: the first long touch after the
  /// mouse on a cell of a report with a tooltip then passes in the test
  /// although it loses its recognizer in the browser.
  Future<void> touchAndHold() async {
    _requireExists('торкнутися й утримати');
    await HarnessFinger.press(() async {
      final finger = await tester.startGesture(
        center,
        kind: PointerDeviceKind.touch,
      );
      const frame = Duration(milliseconds: 50);
      for (
        var held = Duration.zero;
        held < kLongPressTimeout + kPressTimeout;
        held += frame
      ) {
        await tester.pump(frame);
      }
      await finger.up();
    });
    await settle();
  }

  /// A finger presses the centre of the component, moves [by] immediately (a
  /// scroll, not a press) and lifts after [hold], which is longer than a long
  /// press: the movement decides, not the time.
  Future<void> touchAndDrag(
    Offset by, {
    Duration hold = const Duration(milliseconds: 800),
  }) async {
    _requireExists('провести пальцем від');
    await HarnessFinger.press(() async {
      final finger = await tester.startGesture(
        center,
        kind: PointerDeviceKind.touch,
      );
      await tester.pump(const Duration(milliseconds: 50));
      await finger.moveBy(by);
      await tester.pump(hold);
      await finger.up();
    });
    await settle();
  }

  /// Moves the mouse of the test ([HarnessMouse]) over the center of the
  /// component (a hover opens submenus and tooltips) and settles.
  Future<void> hover() async {
    _requireExists('навести мишу на');
    final mouse = await HarnessMouse.of(tester);
    await mouse.moveTo(center);
    await settle();
  }

  /// A click with the test mouse: the pointer moves to the center, and the
  /// button goes down and, after [hold], up, as a hand does it (a menu opened
  /// by hovering must survive the click on its entry).
  Future<void> click({Duration hold = const Duration(milliseconds: 80)}) async {
    _requireExists('клацнути мишею');
    final mouse = await HarnessMouse.of(tester);
    final at = center;
    await mouse.moveTo(at);
    await mouse.down(at);
    await tester.pump(hold);
    await mouse.up();
    await settle();
  }

  /// A mouse click, with keys typed immediately after it, before any frame
  /// (into a dialog that the click opens).
  Future<void> clickWithoutSettle() async {
    _requireExists('клацнути мишею');
    final mouse = await HarnessMouse.of(tester);
    final at = center;
    await mouse.moveTo(at);
    await mouse.down(at);
    await mouse.up();
  }

  /// Holds the mouse button down over the center of the component for [hold],
  /// reads [read] (what the eye sees during the press) and releases the button
  /// outside the component, so the press does nothing.
  Future<T> readWhilePressed<T>(
    T Function() read, {
    Duration hold = const Duration(milliseconds: 300),
  }) async {
    _requireExists('натиснути мишею');
    final mouse = await HarnessMouse.of(tester);
    final at = center;
    await mouse.moveTo(at);
    await mouse.down(at);
    await tester.pump(hold);
    final seen = read();
    await mouse.moveTo(Offset.zero);
    await mouse.up();
    await settle();
    return seen;
  }

  /// A slow click: the test mouse holds its button down longer than a finger's
  /// long press (`kLongPressTimeout`). It is still a click, because a long
  /// press belongs to the finger (`FingerLongPress`).
  Future<void> clickAndHold() =>
      click(hold: kLongPressTimeout + const Duration(milliseconds: 300));

  /// A click with the test mouse while Shift is held (Shift+click selects a
  /// range of cells up to it).
  Future<void> shiftClick() async {
    _requireExists('клацнути мишею з Shift');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await click();
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await settle();
  }

  /// The test mouse presses the center of the component, moves with the button
  /// held down to the center of [to] and releases it there: a drag that selects
  /// the cells in between.
  Future<void> dragWithMouseTo(Harness to) async {
    _requireExists('протягнути мишею від');
    final mouse = await HarnessMouse.of(tester);
    final from = center;
    await mouse.moveTo(from);
    await mouse.down(from);
    await tester.pump(const Duration(milliseconds: 50));
    final end = to.center;
    // In steps, as a hand moves: the cells on the way are passed over.
    for (var i = 1; i <= 4; i++) {
      await mouse.moveTo(Offset.lerp(from, end, i / 4)!);
      await tester.pump();
    }
    await mouse.up();
    await settle();
  }

  /// Scrolls the component into view.
  Future<void> ensureVisible() async {
    _requireExists('прокрутити до');
    await tester.ensureVisible(root);
    await settle();
  }

  /// Moves the keyboard focus to the component without a tap, onto the first
  /// focusable node inside it (a text field, a grid). Harnesses whose tap does
  /// something (a reference field opens its picker) rely on this.
  Future<void> focus() async {
    final node = focusNodeInside(element);
    if (node == null) {
      throw HarnessFailure('$description: немає що фокусувати.');
    }
    node.requestFocus();
    await settle();
  }

  void _requireExists(String action) {
    if (!exists) {
      throw HarnessFailure(
        'Не вдалося $action: не знайдено $description.${absentHint()}',
      );
    }
  }

  // ---- keyboard (to the focused widget) -----------------------------------

  /// Presses and releases [key], then settles.
  Future<void> press(LogicalKeyboardKey key) => keys.press(key);

  /// Ctrl+[key].
  Future<void> ctrl(LogicalKeyboardKey key) => keys.ctrl(key);

  /// Shift+[key].
  Future<void> shift(LogicalKeyboardKey key) => keys.shift(key);

  /// Alt+[key].
  Future<void> alt(LogicalKeyboardKey key) => keys.alt(key);

  /// [modifiers] held while [key] is pressed (Ctrl+Shift+F4).
  Future<void> chord(
    List<LogicalKeyboardKey> modifiers,
    LogicalKeyboardKey key,
  ) => keys.chord(modifiers, key);

  /// Replaces the text of the focused text field (what the IME sends).
  Future<void> typeText(String text) => keys.typeText(text);

  /// Types [text] key by key as key events with characters, which is what
  /// grids, lists, pickers and reference fields react to (a cell starts editing
  /// on the first digit, a list jumps to the letter). A `TextField` takes its
  /// text from the input method, not from key events: use [typeText] or the
  /// `enterText` of its harness.
  Future<void> typeKeys(String text) => keys.typeKeys(text);

  @override
  String toString() => description;
}

/// The focus node a harness [Harness.focus] requests: of the first text
/// field, else of the first focusable `Focus` under [root].
FocusNode? focusNodeInside(Element root) {
  for (final e in [root, ...descendantsOf(root)]) {
    final w = e.widget;
    if (w is EditableText) return w.focusNode;
  }
  for (final e in [root, ...descendantsOf(root)]) {
    final w = e.widget;
    if (w is Focus && w.canRequestFocus != false && w is! FocusScope) {
      final children = childrenOf(e);
      if (children.isEmpty) continue;
      final node = Focus.maybeOf(children.first, createDependency: false);
      if (node != null && node.canRequestFocus && !node.skipTraversal) {
        return node;
      }
      if (node != null && node.canRequestFocus) return node;
    }
  }
  // A part inside a focusable one (the divider of a split pane).
  return Focus.maybeOf(root, createDependency: false);
}

/// The whole widget tree: the scope of page harnesses and of everything the
/// overlay shows (dialogs, menus, snack bars, open lists).
class ScreenHarness extends Harness {
  ScreenHarness(WidgetTester tester)
    : super(
        tester,
        ComputedFinder(() {
          final root = WidgetsBinding.instance.rootElement;
          return root == null ? const [] : [root];
        }, 'екран'),
        'екран',
      );

  /// The currently focused widget, for a failure message or a focus assertion
  /// in a harness.
  String get focusedDescription =>
      FocusManager.instance.primaryFocus?.toString() ?? 'нічого';

  /// The node that currently has the keyboard focus (to open a dialog on the
  /// page that holds it, to check where the focus ended up).
  FocusNode? get focusedNode => FocusManager.instance.primaryFocus;

  /// What a golden image of the whole window is taken of
  /// (`matchesGoldenFile`): the screen with its overlays (dialogs, cards,
  /// open lists).
  Finder get image => root;
}

/// Any widget, by type or key: the generic harness for a part that does not yet
/// have its own harness (a keyed `Text` of a total, a test's own box). In
/// tests, prefer a named getter of a page harness.
class WidgetHarness extends Harness {
  WidgetHarness(super.tester, super.root, super.description);

  static final kind = HarnessKind<WidgetHarness>(
    'віджет',
    (_) => true,
    WidgetHarness.new,
  );

  /// The widget of type [W].
  static HarnessKind<WidgetHarness> ofType<W extends Widget>() =>
      HarnessKind<WidgetHarness>('$W', (w) => w is W, WidgetHarness.new);

  /// The `Text.data` of the root when it is a `Text`, else [text].
  String get value {
    final w = element.widget;
    if (w is Text) return w.data ?? w.textSpan?.toPlainText() ?? '';
    return text;
  }

  /// Render objects of type [R] under the component (measuring tests).
  List<R> renderObjects<R extends RenderObject>() => [
    for (final e in [element, ...descendantsOf(element)])
      if (e.renderObject case final R r when e is RenderObjectElement) r,
  ];
}

/// The keyboard focus as a whole (the tests of shortcuts after a route
/// change check where it ended up).
extension FocusState on ScreenHarness {
  /// Whether some node has the primary focus.
  bool get hasPrimaryFocus => FocusManager.instance.primaryFocus != null;

  /// Whether the primary focus sits on a scope (no widget has it).
  bool get focusIsOnScope =>
      FocusManager.instance.primaryFocus is FocusScopeNode;

  /// Whether the focused widget is inside a widget of type [W].
  bool focusInside<W extends Widget>() =>
      FocusManager.instance.primaryFocus?.context
          ?.findAncestorWidgetOfExactType<W>() !=
      null;
}

/// Icons under a harness (the ✓ of the chosen entry of a menu).
extension IconLookup on Harness {
  /// How many icons [icon] there are under the component.
  int countIcon(IconData icon) => inside(find.byIcon(icon)).evaluate().length;

  bool hasIcon(IconData icon) => countIcon(icon) > 0;
}

/// The tooltips with exactly [message], including those kept out of the
/// semantics tree (`excludeFromSemantics`), which `find.byTooltip` does not
/// find for the `Tooltip` of `material_ui`.
Finder tooltipFinder(String message) => find.byWidgetPredicate(
  (w) =>
      w is Tooltip &&
      (w.message ?? w.richMessage?.toPlainText() ?? '') == message,
  description: 'підказка «$message»',
);
