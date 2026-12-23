import 'package:flutter/foundation.dart';

/// What is open over a page and is not a route itself (the drawer «☰», search
/// results laid over the page, a sheet drawn by the page itself): the system
/// «назад» closes the top one first, not the page under it («Системний
/// «назад»»).
///
/// One rule for the whole client, kept by [PageBackKeys] of the shell:
/// * a build with its own window (`popRoute`, the Android button and gesture):
///   the top layer closes, the page stays;
/// * a browser and the window of an installed web app (the browser history):
///   while a layer is open the page has one more entry, «назад» removes it and
///   closes the top layer; a layer closed another way removes the entry.
///
/// A dialog and a bottom sheet of the seam (`showAppDialog`) are routes of the
/// navigator: in a build with its own window they close before the page on
/// their own. In a browser the navigator has no entry for them, so the seam
/// registers each as a layer too ([open] with `route`, at any width): the
/// browser's «назад» closes it, not the page under it. A module's side panel
/// over the page (`ShellDockArea`) is a layer as well, and what its content
/// lays over itself (a list of conversations) is a layer inside it ([open] with
/// `within`). A layer the navigator does not know about is registered like
/// this:
///
/// ```dart
/// _layer = BackLayers.open(onBack: close);   // when it opens
/// _layer?.close(); _layer = null;            // when it closes
/// ```
///
/// One order for every layer: the one opened last closes first (the drawer «☰»,
/// a dialog, a module's panel, a layer inside the panel).
abstract final class BackLayers {
  static final List<BackLayer> _open = [];

  /// How many layers currently take «назад» (one that is deciding does not,
  /// [BackLayer.suspend]); the shell listens to keep the browser entry.
  static final ValueNotifier<int> count = ValueNotifier(0);

  /// Opens a layer over the page: [onBack] closes it when «назад» reaches it,
  /// and the layer then calls [BackLayer.close] itself, as on any close. With
  /// [route] it is a navigator route (a dialog of the seam): it closes with its
  /// page on its own, so when the program goes to another page, it is left to
  /// close that way ([closeForNavigation]).
  ///
  /// [within] is a layer this one is part of (the list of conversations inside
  /// a module's panel): this layer closes before [within], like any layer
  /// opened later; it goes when [within] closes (its [onBack] is not called,
  /// since what holds it goes too), and a move to another page closes [within]
  /// together with it, not it alone. If [within] is already closed, the layer
  /// is closed at once.
  static BackLayer open({
    required VoidCallback onBack,
    bool route = false,
    BackLayer? within,
  }) {
    final layer = BackLayer._(onBack, route: route, within: within);
    if (within != null && !within.isOpen) return layer;
    _open.add(layer);
    _recount();
    return layer;
  }

  /// Whether a layer that takes «назад» is open over the page.
  static bool get any => count.value > 0;

  /// The last opened layer that is still open (a suspended one too); `null` if
  /// there is none. Code that opens a layer through another one (a dialog of
  /// the seam) gets it this way, to open layers [within] it.
  static BackLayer? get last => _open.lastOrNull;

  /// The top layer that takes «назад».
  static BackLayer? get _top {
    for (final layer in _open.reversed) {
      if (!layer._suspended) return layer;
    }
    return null;
  }

  /// «Назад»: closes the layer opened last; returns `false` if none is open.
  static bool closeTop() {
    final top = _top;
    if (top == null) return false;
    top._onBack();
    // A layer that did not close itself is removed anyway, so «назад» never
    // gets stuck on it, unless it is deciding whether to close
    // ([BackLayer.suspend]: a dialog that asks first).
    if (top.isOpen && !top._suspended) top.close();
    return true;
  }

  /// The program goes to another page while layers are open: the top one
  /// closes, unless it is a route (a dialog closes with its page on its own, or
  /// stays if it does not belong to the page, like the problem report).
  static void closeForNavigation() {
    var top = _top;
    // A layer inside another one goes with it: a module's panel closes together
    // with its list of conversations.
    for (var outer = top?.within; outer != null && outer.isOpen;) {
      top = outer;
      outer = outer.within;
    }
    if (top == null || top.route) return;
    top._onBack();
    if (top.isOpen && !top._suspended) top.close();
  }

  static void _recount() {
    count.value = _open.where((l) => !l._suspended).length;
  }

  /// Whether the last closed layer asked to keep the browser entry
  /// ([BackLayer.close] `navigates`); the shell reads and resets it.
  static bool takeKeepEntry() {
    final keep = _keepEntry;
    _keepEntry = false;
    return keep;
  }

  static bool _keepEntry = false;

  /// Forgets every layer because the shell that kept them is gone (the last
  /// `PageBackKeys` was disposed: the session ended and the client went to the
  /// login screen). What was open over its pages went with it, and a navigator
  /// route removed with the shell notifies no observer (a «⋮» menu open when
  /// the session ended, `MenuRouteLayers`), so its layer would take the first
  /// «назад» after the next login.
  static void forgetAll() {
    _open.clear();
    _keepEntry = false;
    count.value = 0;
  }

  /// Forgets every layer (tests).
  @visibleForTesting
  static void reset() => forgetAll();
}

/// One layer of [BackLayers].
class BackLayer {
  BackLayer._(this._onBack, {required this.route, this.within});

  final VoidCallback _onBack;

  /// A route of the navigator ([BackLayers.open]).
  final bool route;

  /// The layer this one is part of ([BackLayers.open]).
  final BackLayer? within;

  /// Whether this layer is inside [outer], at any depth.
  bool _inside(BackLayer outer) {
    for (var l = within; l != null; l = l.within) {
      if (identical(l, outer)) return true;
    }
    return false;
  }

  bool _suspended = false;

  /// Whether the layer is still open.
  bool get isOpen => BackLayers._open.contains(this);

  /// Called when «Назад» came and the layer asked whoever closes it (a dialog
  /// that asks its own question: a card with unsaved changes). Until it closes
  /// ([close]) or stays ([resume]), it takes no «назад» and holds no browser
  /// entry: the «назад» that came has used it up.
  void suspend() {
    if (_suspended || !isOpen) return;
    _suspended = true;
    BackLayers._recount();
  }

  /// The layer stayed open after [suspend], so it takes «назад» again, with a
  /// new browser entry.
  void resume() {
    if (!_suspended) return;
    _suspended = false;
    if (isOpen) BackLayers._recount();
  }

  /// Closes the layer (by «назад», Esc, a tap on its scrim, a choice). With
  /// [navigates] the program goes to another page at once: the browser entry is
  /// left in place instead of sending the browser «назад», which would race the
  /// new address, and whoever navigates puts the new address in its place
  /// (`Router.neglect`, as the shell does for a section of the drawer «☰»).
  /// Then one «назад» from the new page shows the page under the layer.
  ///
  /// The layers inside it ([BackLayers.open] `within`) close with it.
  void close({bool navigates = false}) {
    if (!BackLayers._open.remove(this)) return;
    BackLayers._open.removeWhere((l) => l._inside(this));
    if (navigates) BackLayers._keepEntry = true;
    BackLayers._recount();
  }
}
