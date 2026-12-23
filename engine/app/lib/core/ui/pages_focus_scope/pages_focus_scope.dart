import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../editor_pause.dart';
import '../typed_ahead.dart' show PageKeyboard, typedCharacter;

/// The focus scope around the page navigator (the router's `ShellRoute`,
/// `shell/router.dart`): an incoming page does not take the keyboard from a
/// text field outside the pages («жодна набрана цифра не губиться»).
///
/// The navigator gives every page it pushes or adds the focus of the page's own
/// scope: it asks the scope around itself to make that scope its first focus
/// (`setFirstFocus`), and once the push is done it asks the same outer scope
/// for the focus (`requestFocus`). The new page then focuses one of its nodes:
/// an autofocus, or its table once the rows have come. Without a separate scope
/// around the navigator, the outer one is a shell scope that also holds a
/// module's panel, so a user typing in the panel loses the keyboard to the
/// page. `_Keeper` in `typed_ahead.dart` gives it back a moment later, but by
/// then the text field has closed its connection to the browser's input and
/// reopened it. On the web with the semantics tree on, the engine turns the
/// text field off and gives the DOM focus to the view until the field changes:
/// the keys go to the new page («Skilk» of «Skilky kavy…»), and a field that
/// types no key itself takes nothing more at all.
///
/// Hence this scope around the navigator. The navigator's request for the focus
/// is held if the user is typing in a text field outside the pages
/// ([PageKeyboard.fieldOutside]: a module's panel, a dialog over the shell).
/// Typing means that the field's text changed since their last click or
/// non-typing key: a page they opened themselves, via «Відкрити документ» in
/// the panel or Enter, takes the keyboard as usual. The request is held as
/// `Navigator.requestFocus: false` would hold it for that one push. In
/// addition, for a moment ([PagesFocusScope.holdFor]) no node of the pages
/// takes the focus by itself (`descendantsAreFocusable`), so the field keeps
/// its focus, connection and input. The hold ends immediately when the user
/// moves on: a pointer press, a non-typing key (Tab, Esc, Enter, an arrow, a
/// shortcut), or the focus leaving the field. The page gets the keyboard when
/// the user comes back to the pages (a click, Tab, Esc in the panel), including
/// its autofocus field (`PageKeyboard.isWithPages`). A page that takes the
/// focus after the hold is over is handled by `_Keeper`.
///
/// With any other focus (in the pages, on a shell button, none), the navigator
/// focuses the page as Flutter normally does, also when the focused field
/// belongs to a page that is going away. Only the navigator's requests come
/// here: nothing else holds this scope, and a focus requested for a node of the
/// pages (a click, Tab, a closing dialog that gives the focus back) goes to
/// that node.
class PagesFocusScope extends StatefulWidget {
  const PagesFocusScope({required this.child, super.key});

  /// The navigator of the pages.
  final Widget child;

  /// How long no node of the pages takes the focus by itself after a page
  /// arrives while the keyboard is outside them. It covers the page's first
  /// frames and the server's response with its content.
  static const holdFor = Duration(seconds: 1);

  @override
  State<PagesFocusScope> createState() => _PagesFocusScopeState();
}

class _PagesFocusScopeState extends State<PagesFocusScope> {
  final _node = PagesFocusScopeNode();

  @override
  void dispose() {
    _node.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      FocusScope(node: _node, child: widget.child);
}

/// The node of [PagesFocusScope]: the requests of the navigator that would
/// take the keyboard from a text field outside the pages are held.
@visibleForTesting
class PagesFocusScopeNode extends FocusScopeNode {
  PagesFocusScopeNode()
    : super(
        debugLabel: 'Pages',
        // Transparent for Tab: from the edge of a page on to the panel, the
        // menu and the top bar, as without this scope (the routes go to
        // their parent scope, `kDefaultRouteTraversalEdgeBehavior`).
        traversalEdgeBehavior: TraversalEdgeBehavior.parentScope,
        directionalTraversalEdgeBehavior: TraversalEdgeBehavior.parentScope,
      ) {
    FocusManager.instance.addListener(_onFocus);
    FocusManager.instance.addEarlyKeyEventHandler(_onKey);
    GestureBinding.instance.pointerRouter.addGlobalRoute(_onPointer);
  }

  /// The text field outside the pages the keyboard is kept in; `null` when
  /// the nodes of the pages take the focus as they do.
  FocusNode? _keptIn;
  Timer? _until;

  /// Set when the navigator asked to make a page's scope the first focus of the
  /// pages while the keyboard was in a text field outside them: the focus
  /// request that ends that push is held too.
  bool _held = false;

  /// Whether the nodes of the pages do not take the focus by themselves
  /// now: the keyboard is kept in a text field outside them.
  bool get keeping => _keptIn != null;

  /// The text field outside the pages that the primary focus last came to
  /// ([_onFocus]). It is recorded when the focus arrives rather than looked up
  /// while the navigator builds a page, because the same build may remove the
  /// focused node's element (a page that goes away, a whole app replaced).
  FocusNode? _field;

  /// The text controller of [_field] and the text it had last ([_onText]).
  TextEditingController? _controller;
  String _text = '';

  /// Whether the user has moved on since they last changed the field's text:
  /// pressed a pointer (a click on «Відкрити документ» in the panel) or a key
  /// that types nothing (Enter, Tab, a shortcut). A page that comes then is one
  /// they opened and takes the keyboard as usual; only a page that comes while
  /// they type is held.
  bool _moved = true;

  /// The text field outside the pages that the user is typing in; `null` if a
  /// navigator request should go through unchanged.
  FocusNode? get _fieldOutside {
    if (_moved) return null;
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null || !identical(focus, _field)) return null;
    if (focus.ancestors.contains(this)) return null;
    return focus;
  }

  /// Makes the scope of a pushed or added page the first focus of the pages,
  /// unless the keyboard is in a text field outside them.
  @override
  void setFirstFocus(FocusScopeNode scope) {
    final field = _fieldOutside;
    _held = field != null;
    if (field != null) {
      _keep(field);
      return;
    }
    super.setFirstFocus(scope);
  }

  /// The navigator calls this after a push to move the focus into the pages.
  /// The request is held if the keyboard is in a text field outside them, or
  /// was when the page came ([setFirstFocus]). A request for a [node] is a
  /// deliberate choice of that node and goes through unchanged.
  @override
  void requestFocus([FocusNode? node]) {
    if (node == null) {
      final field = _fieldOutside;
      if (field != null) _keep(field);
      if (field != null || _held) return;
    }
    super.requestFocus(node);
  }

  void _keep(FocusNode field) {
    PageKeyboard.keptFrom(field);
    _keptIn = field;
    _until?.cancel();
    _until = Timer(PagesFocusScope.holdFor, _letGo);
    descendantsAreFocusable = false;
  }

  /// Lets the nodes of the pages take the focus again.
  void _letGo() {
    _until?.cancel();
    _until = null;
    if (_keptIn == null) return;
    _keptIn = null;
    descendantsAreFocusable = true;
    // A `Focus` in the pages that was notified of a node change during the hold
    // (a button enabled once the rows came) has recorded «cannot take the
    // focus» in its semantics (`focusable`). It is not notified when the scope
    // above lets go, so every node is made to notify once more here, with
    // nothing actually changed.
    for (final node in descendants) {
      node.skipTraversal = !node.skipTraversal;
      node.skipTraversal = !node.skipTraversal;
    }
  }

  void _onFocus() {
    final focus = FocusManager.instance.primaryFocus;
    final inPages =
        focus == null ||
        identical(focus, this) ||
        focus.ancestors.contains(this);
    final field = inPages ? null : PageKeyboard.fieldOutside(focus);
    if (!identical(field, _field)) {
      _controller?.removeListener(_onText);
      _field = field;
      _controller = field == null
          ? null
          : EditorPause.editableOf(field)?.widget.controller;
      _text = _controller?.text ?? '';
      _controller?.addListener(_onText);
    }
    if (_keptIn != null && !identical(focus, _keptIn)) _letGo();
  }

  /// The field's text changed, so the user is typing (moving the caret alone is
  /// not typing).
  void _onText() {
    final text = _controller?.text ?? '';
    if (text == _text) return;
    _text = text;
    _moved = false;
  }

  void _onPointer(PointerEvent event) {
    if (event is! PointerDownEvent) return;
    _moved = true;
    _letGo();
  }

  /// A key that types into the field keeps the hold going; any other key (Tab,
  /// Esc, Enter, an arrow, a shortcut) means the user has moved on.
  KeyEventResult _onKey(KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    final key = event.logicalKey;
    final typing =
        typedCharacter(event) != null ||
        key == LogicalKeyboardKey.backspace ||
        key == LogicalKeyboardKey.delete ||
        _modifiers.contains(key);
    if (!typing) {
      _moved = true;
      _letGo();
    }
    return KeyEventResult.ignored;
  }

  static final _modifiers = {
    LogicalKeyboardKey.shiftLeft,
    LogicalKeyboardKey.shiftRight,
    LogicalKeyboardKey.controlLeft,
    LogicalKeyboardKey.controlRight,
    LogicalKeyboardKey.altLeft,
    LogicalKeyboardKey.altRight,
    LogicalKeyboardKey.metaLeft,
    LogicalKeyboardKey.metaRight,
    LogicalKeyboardKey.altGraph,
    LogicalKeyboardKey.capsLock,
  };

  @override
  void dispose() {
    _until?.cancel();
    _controller?.removeListener(_onText);
    FocusManager.instance.removeListener(_onFocus);
    FocusManager.instance.removeEarlyKeyEventHandler(_onKey);
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_onPointer);
    super.dispose();
  }
}
