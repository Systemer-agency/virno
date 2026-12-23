import 'dart:async';
import 'dart:js_interop';
import 'dart:ui' show Tristate;

import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:web/web.dart' as web;

import 'focus_action_guard.dart';

/// Web: see `semantics_focus_keeper.dart`.
abstract final class SemanticsFocusKeeper {
  static bool _installed = false;

  /// Listens to `focusout` and `blur` on the whole document in the capture
  /// phase, so it runs before the engine's listener on `flutter-view` and the
  /// `blur` listener of a semantic text field on its own `input`.
  static void install() {
    if (_installed) return;
    _installed = true;
    final capture = web.AddEventListenerOptions(capture: true);
    web.document.addEventListener('focusout', _onFocusOut.toJS, capture);
    web.document.addEventListener('blur', _onBlur.toJS, capture);
    web.document.addEventListener('focusin', _onFocusIn.toJS, capture);
    web.document.addEventListener('focus', _onFocus.toJS, capture);
    web.document.addEventListener('pointerdown', _onPointerDown.toJS, capture);
    final body = web.document.body;
    if (body != null) {
      web.MutationObserver(
        _onMutations.toJS,
      ).observe(body, web.MutationObserverInit(childList: true, subtree: true));
    }
  }

  /// Whether the text of a key typed now goes to a text field of the page: the
  /// DOM focus is on an `input` or a `textarea` (the one of a semantic text
  /// field, or the hidden one of text editing without semantics). A key whose
  /// target is anything else (a node of the semantics tree, the view) brings no
  /// text at all: the browser types nothing (`keepTypedKey`).
  static bool get textFieldHasFocus {
    final active = web.document.activeElement;
    if (active == null || !active.isA<web.HTMLElement>()) return false;
    final element = active as web.HTMLElement;
    final tag = element.tagName.toLowerCase();
    return tag == 'input' || tag == 'textarea' || element.isContentEditable;
  }

  /// The semantics tree identifier of the field whose text input has the DOM
  /// focus (`field:<name>`, `table:<name>/<row>/field:<name>`); `null` if no
  /// text field has it or the input belongs to no field (the hidden input of
  /// text editing without semantics).
  ///
  /// After Enter the framework focuses the next field immediately, but the
  /// engine moves the DOM focus to its `input` only with the semantics update
  /// of a later frame. Until then the browser types the text of a key into the
  /// `input` of the field the framework has left, and nothing takes it («м.
  /// Київ» → «. Київ» after Enter in a date; `keepTypedKey`).
  static String? get focusedFieldId {
    if (!textFieldHasFocus) return null;
    web.Element? e = web.document.activeElement;
    while (e != null) {
      final id = e.getAttribute('flt-semantics-identifier');
      if (id != null && (id.startsWith('field:') || id.contains('/field:'))) {
        return id;
      }
      e = e.parentElement;
    }
    return null;
  }

  /// The semantics tree element that has the DOM focus now (see
  /// [_onMutations]).
  static web.HTMLElement? _focused;

  static void _onFocusIn(web.Event event) {
    final target = event.target;
    if (target == null || !target.isA<web.HTMLElement>()) {
      _focused = null;
      return;
    }
    final element = target as web.HTMLElement;
    _focused = _isSemantic(element) ? element : null;
  }

  /// The keeper is giving the DOM focus back ([_refocus]).
  static bool _refocusing = false;

  /// Gives only the DOM focus back to [element]: the engine's
  /// `SemanticsAction.focus` for it is dropped ([_onFocus]).
  static void _refocus(web.HTMLElement element) {
    _refocusing = true;
    try {
      element.focus(web.FocusOptions(preventScroll: true));
    } finally {
      _refocusing = false;
    }
  }

  /// Handles a DOM `focus` of a semantics tree element in the capture phase,
  /// before the engine's listener on the element, which tells the framework
  /// «focus this node» (`SemanticsAction.focus`), in a zero timer when the
  /// engine renders a frame. An action that asks for nothing new is noted here,
  /// and `FocusActionGuard` drops it when it comes. This covers the `input` of
  /// a text field the framework already focuses (the engine moves the DOM focus
  /// there with the semantics update; its action came up to a second late and
  /// took the focus back from the fields typed into since), and any element the
  /// keeper itself gives the focus back to (the action of a list field took the
  /// focus back from the next field after Enter). A node of the tree the engine
  /// focuses itself sends no action (`AccessibilityFocusManager`), so it is not
  /// noted.
  static void _onFocus(web.Event event) {
    final target = event.target;
    if (target == null || !target.isA<web.HTMLElement>()) return;
    final element = target as web.HTMLElement;
    if (!_isSemantic(element)) return;
    final node = _frameworkNode(element.closest('flt-semantics')?.id);
    if (node == null) return;
    final input = element.tagName.toLowerCase() != 'flt-semantics';
    if (_refocusing ||
        (input && node.flagsCollection.isFocused == Tristate.isTrue)) {
      FocusActionGuard.noteRedundant(node.id);
    }
  }

  /// A node of the semantics tree or the `input` / `textarea` of a
  /// semantic text field.
  static bool _isSemantic(web.HTMLElement element) {
    final tag = element.tagName.toLowerCase();
    return tag == 'flt-semantics' ||
        ((tag == 'input' || tag == 'textarea') &&
            element.closest('flt-semantics') != null);
  }

  /// Runs after the engine changes the DOM of the tree. When the engine
  /// reorders the children of a node (their order follows the geometry: a
  /// message under a field that appears or goes away moves the fields of the
  /// other column), it takes the focused element out and puts it back. Chrome
  /// sends no `blur` / `focusout` for that: the focus just falls to `body`, and
  /// the engine gives it back only with a later tree update, so the letters
  /// typed in between are lost («Олена КОВАЛЬ» → «Олена КВАЛЬ» in «Головний
  /// бухгалтер» of the wizard). The observer runs right after the engine's
  /// change, before the next key, and gives the focus back, but only while the
  /// framework still focuses the node.
  static void _onMutations(
    JSArray<web.MutationRecord> records,
    web.MutationObserver observer,
  ) {
    _keepIdentifiers(records);
    final element = _focused;
    if (element == null) return;
    final active = web.document.activeElement;
    if (active == element) return;
    if (active != null && active != web.document.body) return;
    if (!web.document.hasFocus() || !element.isConnected) return;
    if (element.closest('flutter-view') == null) return;
    if (element.tagName.toLowerCase() == 'flt-semantics' &&
        !element.hasAttribute('tabindex')) {
      return;
    }
    // The framework has moved on (the engine blurred the element on
    // purpose): the focus stays where it is.
    if (!_focusedInFramework(element)) return;
    _refocus(element);
  }

  /// The element of the page that lost the focus to nothing because the engine
  /// moved it, or `null` if the loss is a real one.
  ///
  /// Only a node of the semantics tree (`flt-semantics`) or the `input` /
  /// `textarea` of a semantic text field counts, if it is still in the page and
  /// loses the focus to nothing while the tab keeps it: the engine moved it to
  /// a new parent. Leaving the tab or the window (`hasFocus` false), going to
  /// another element (the framework focused another node, the engine gave the
  /// focus to the view after the text field closed) and an element the
  /// framework removed pass as they are.
  static web.HTMLElement? _moved(web.Event event) {
    if (!event.isA<web.FocusEvent>()) return null;
    final focus = event as web.FocusEvent;
    final target = focus.target;
    if (target == null || !target.isA<web.HTMLElement>()) return null;
    final element = target as web.HTMLElement;
    final tag = element.tagName.toLowerCase();
    final semanticsNode = tag == 'flt-semantics';
    final textInput =
        (tag == 'input' || tag == 'textarea') &&
        element.closest('flt-semantics') != null;
    if (!semanticsNode && !textInput) return null;
    if (focus.relatedTarget != null || !web.document.hasFocus()) return null;
    if (!element.isConnected || element.closest('flutter-view') == null) {
      return null;
    }
    return element;
  }

  /// When the user last pressed a pointer (`performance.now()`, ms): focus
  /// taken away before that press is not given back ([_giveBack]).
  static double _pointerAt = -1e9;

  static void _onPointerDown(web.Event _) {
    _pointerAt = web.window.performance.now();
  }

  /// The element of the node the framework focuses, when the engine is giving
  /// its DOM focus to a node the framework does not focus; `null` if the move
  /// is a real one.
  ///
  /// A route node of the semantics tree that the engine recreates (a dialog
  /// over it closed, a page opened beside a panel) focuses the first focusable
  /// node inside it, unless a node of the same update asks for the focus itself
  /// (`SemanticRouteBase._setDefaultFocus`, Flutter 3.47.7). The `input` of a
  /// semantic text field does not ask (`SemanticTextField.update` focuses it
  /// directly). So when that field is outside the route (the question field of
  /// the «Помічник» panel beside the page), the page takes its DOM focus: after
  /// a dialog opened from the field (F2, Ctrl+K, the consent) the browser focus
  /// is on «Робочий стіл…» while the framework's stays on the field. The
  /// letters then reach the field only through the keys of the framework, and
  /// after a click into the field and fast typing only the first letter stays.
  /// The user works in the framework, so its focus wins.
  ///
  /// This applies only to a move the engine makes while it applies a tree
  /// update: the framework sends the update inside its frame
  /// (`PipelineOwner.flushSemantics`, the phase of the persistent callbacks),
  /// the engine moves the DOM focus in it, and the browser sends the `blur`
  /// immediately. Whatever the user does happens between the frames and passes
  /// as it is: a click, the Tab of the browser, a screen reader that moves its
  /// cursor and the focus with it (the engine tells the framework of that focus
  /// only after the `blur`, so the flags of the framework could not tell it
  /// from the engine's move). So does a move to the node the framework focuses
  /// (Tab, Enter, a dialog) and leaving the tab.
  static web.HTMLElement? _takenByRoute(web.Event event) {
    if (!event.isA<web.FocusEvent>()) return null;
    final focus = event as web.FocusEvent;
    final target = focus.target;
    final to = focus.relatedTarget;
    if (target == null || !target.isA<web.HTMLElement>()) return null;
    if (to == null || !to.isA<web.HTMLElement>()) return null;
    final element = target as web.HTMLElement;
    final next = to as web.HTMLElement;
    if (!_isSemantic(element) || !element.isConnected) return null;
    if (next.tagName.toLowerCase() != 'flt-semantics') return null;
    if (element.closest('flutter-view') == null ||
        next.closest('flutter-view') == null) {
      return null;
    }
    if (SchedulerBinding.instance.schedulerPhase !=
        SchedulerPhase.persistentCallbacks) {
      return null;
    }
    if (!web.document.hasFocus()) return null;
    if (!_focusedInFramework(element) || _focusedInFramework(next)) {
      return null;
    }
    return element;
  }

  /// Gives [element] back the DOM focus the engine gave away at [takenAt]
  /// ([_takenByRoute]), while the framework still focuses its node rather than
  /// the one that took the focus, and no pointer has been pressed since.
  static void _giveBack(web.HTMLElement element, double takenAt) {
    if (!element.isConnected || !web.document.hasFocus()) return;
    if (_pointerAt >= takenAt) return;
    final active = web.document.activeElement;
    if (active == element) return;
    if (!_focusedInFramework(element)) return;
    if (active != null &&
        active != web.document.body &&
        active.isA<web.HTMLElement>()) {
      final now = active as web.HTMLElement;
      if (!_isSemantic(now) || _focusedInFramework(now)) return;
    }
    _refocus(element);
  }

  /// A semantic text field reacts to the `blur` of its `input`: it stops taking
  /// the typed text (`SemanticsTextEditingStrategy.deactivate`) and, a moment
  /// later, gives the DOM focus to the view, even if the same `input` has got
  /// the focus back. The keys typed then reach the framework without their
  /// text, and a reference field is searched by the first letter only («Смак»
  /// found by «С», Enter took «Київська митниця»; Ins opened the card with an
  /// empty name). A moved `input` therefore keeps its text field active.
  static void _onBlur(web.Event event) {
    final taken = _takenByRoute(event);
    if (taken != null) {
      // The text field stays active, and its `input` gets the focus back once
      // the engine has finished the update that took it: in a microtask, right
      // after the frame the update came in and before the next key. A timer
      // would run ≈17 ms later, after the keys typed meanwhile had gone to the
      // node of the page.
      event.stopPropagation();
      final takenAt = web.window.performance.now();
      scheduleMicrotask(() => _giveBack(taken, takenAt));
      return;
    }
    final element = _moved(event);
    if (element == null) return;
    final tag = element.tagName.toLowerCase();
    if (tag != 'input' && tag != 'textarea') return;
    event.stopPropagation();
  }

  static void _onFocusOut(web.Event event) {
    final element = _moved(event);
    if (element == null) return;
    final view = element.closest('flutter-view')!;
    event.stopPropagation();
    final tag = element.tagName.toLowerCase();
    if (tag == 'input' || tag == 'textarea') {
      // The `input` gets its focus back only while the framework still focuses
      // its field. After a choice in the list under a field, or Enter in
      // «Сума», the framework has moved on to the next field and the old
      // `input` lost the focus to nothing first; taking it back would pull the
      // framework back too.
      Timer.run(() {
        final active = web.document.activeElement;
        if (active != null && active != web.document.body) return;
        if (!web.document.hasFocus() || !element.isConnected) return;
        if (!_focusedInFramework(element)) return;
        _refocus(element);
      });
      return;
    }
    // After the engine has finished the update: the element is in its new
    // parent, and a node the framework focused meanwhile has its focus.
    Timer.run(() {
      final active = web.document.activeElement;
      if (active != null && active != web.document.body) return;
      if (!web.document.hasFocus()) return;
      final back = element.isConnected && element.hasAttribute('tabindex')
          ? element
          : view as web.HTMLElement;
      _refocus(back);
    });
  }

  /// Whether the framework currently focuses the semantics tree node that owns
  /// [element] (its `flt-semantics` host, `id="flt-semantic-node-<id>"`).
  static bool _focusedInFramework(web.HTMLElement element) {
    final node = _frameworkNode(element.closest('flt-semantics')?.id);
    return node != null && node.flagsCollection.isFocused == Tristate.isTrue;
  }

  static const _nodePrefix = 'flt-semantic-node-';

  /// The node of the framework's semantics tree whose element has the id
  /// [elementId] (`flt-semantic-node-<id>`); `null` if there is none.
  static SemanticsNode? _frameworkNode(String? elementId) {
    if (elementId == null || !elementId.startsWith(_nodePrefix)) return null;
    final id = int.tryParse(elementId.substring(_nodePrefix.length));
    if (id == null) return null;
    for (final view in RendererBinding.instance.renderViews) {
      final node = view.owner?.semanticsOwner?.getSemanticsNode(id);
      if (node != null) return node;
    }
    return null;
  }

  /// Repairs what the engine breaks when a node of the tree changes its role
  /// (see `semantics_focus_keeper.dart`): restores the identifier of the node
  /// on its new element, and cleans the `aria-owns` of a parent that still
  /// names an element gone from the page.
  static void _keepIdentifiers(JSArray<web.MutationRecord> records) {
    var removed = false;
    for (final record in records.toDart) {
      final added = record.addedNodes;
      for (var i = 0; i < added.length; i++) {
        final node = added.item(i);
        if (node == null || !node.isA<web.HTMLElement>()) continue;
        final element = node as web.HTMLElement;
        if (element.tagName.toLowerCase() != 'flt-semantics' ||
            element.hasAttribute(_identifierAttribute)) {
          continue;
        }
        final identifier = _frameworkNode(element.id)?.identifier ?? '';
        if (identifier.isNotEmpty) {
          element.setAttribute(_identifierAttribute, identifier);
        }
      }
      removed = removed || record.removedNodes.length > 0;
    }
    if (removed) _dropDanglingOwns();
  }

  static const _identifierAttribute = 'flt-semantics-identifier';

  /// A node owns an overlay shown over it (the list under a reference cell) for
  /// the screen reader (`aria-owns`); when the overlay goes away, the engine
  /// leaves its id in the attribute. This removes the id, and the attribute too
  /// if it names nothing else.
  static void _dropDanglingOwns() {
    final owners = web.document.querySelectorAll('flt-semantics[aria-owns]');
    for (var i = 0; i < owners.length; i++) {
      final owner = owners.item(i);
      if (owner == null || !owner.isA<web.HTMLElement>()) continue;
      final element = owner as web.HTMLElement;
      final ids = (element.getAttribute('aria-owns') ?? '')
          .split(' ')
          .where((id) => id.isNotEmpty)
          .toList();
      final alive = [
        for (final id in ids)
          if (web.document.getElementById(id) != null) id,
      ];
      if (alive.length == ids.length) continue;
      if (alive.isEmpty) {
        element.removeAttribute('aria-owns');
      } else {
        element.setAttribute('aria-owns', alive.join(' '));
      }
    }
  }
}
