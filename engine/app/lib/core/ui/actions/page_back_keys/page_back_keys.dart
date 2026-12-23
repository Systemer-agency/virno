import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../app_dialog/app_dialog.dart' show DialogHost;
import '../../page_frame/page_frame.dart';
import '../../unload_guard.dart' show LeaveGuards;
import '../app_commands.dart';
import 'back_history.dart';
import 'back_layers.dart';

export 'back_history.dart';
export 'back_layers.dart';
export 'menu_route_layers.dart';

/// The «Назад» keys of every page and the system «назад»: Esc outside a text
/// field and Alt+← go back from the page that holds the focus, the same way its
/// «←» does ([PageBack]): the page's own close with its questions about unsaved
/// changes (`PageFrame.onBack`), a pop, or the parent route.
///
/// These keys come last: [child] (the shell with its pages) and every page in
/// it get them first. A page that handles Esc, Alt+← or Alt+→ itself (a form
/// closes with Esc from its fields, a report goes back through its drill-down,
/// «Можливості програми» walks its history) keeps them; they reach here only
/// when nothing under the focus took them. They do nothing while a dialog or a
/// menu has the focus, or on a page without «←» (a section of the menu), and
/// Esc passes on (a browser leaves its full screen).
///
/// The router's system «назад» (`popRoute`: the Android button and gesture in a
/// native build) goes the same way, and passes on to the router when the page
/// has nowhere to go. In a browser and in the window of an installed program
/// the browser history gives the same pages: a page pushed over another one has
/// its own entry, and leaving a form with unsaved changes through it asks too
/// (`LeaveGuards.onExit`).
///
/// In a build with its own window, the mouse's side button «назад» is the
/// system «назад»: a browser walks its history with that button by itself, but
/// a window receives it as a pointer press like any other.
///
/// **What is open over the page goes first** ([BackLayers]): the system «назад»
/// closes the top layer (the drawer «☰», search results over the page, a
/// module's panel over it and what its content lays over itself), not the page
/// under it. A dialog or a menu is a route: the router closes it first. In a
/// browser the layers have their own history entry ([BackHistory]): the
/// browser's «назад», however pressed, removes it and closes the top layer; a
/// dialog and a bottom sheet of the seam are layers there too, at any width
/// (the seam registers them), so «назад» closes them, not the page under them.
class PageBackKeys extends StatefulWidget {
  const PageBackKeys({super.key, required this.child});

  final Widget child;

  @override
  State<PageBackKeys> createState() => _PageBackKeysState();
}

class _PageBackKeysState extends State<PageBackKeys> {
  ChildBackButtonDispatcher? _dispatcher;

  /// How many shells currently keep the layers: one, or two for a frame while a
  /// new shell replaces the old one.
  static int _mounted = 0;

  @override
  void initState() {
    super.initState();
    _mounted++;
    BackLayers.count.addListener(_onLayers);
    LeaveGuards.asking.addListener(_scheduleSync);
    GestureBinding.instance.pointerRouter.addGlobalRoute(_onPointer);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final router = GoRouter.maybeOf(context);
    if (router != _router) {
      _router?.routeInformationProvider.removeListener(_onRoute);
      _router?.routerDelegate.removeListener(_onPage);
      _router = router
        ?..routeInformationProvider.addListener(_onRoute)
        ..routerDelegate.addListener(_onPage);
    }
    final parent = Router.maybeOf(context)?.backButtonDispatcher;
    if (_dispatcher?.parent == parent) return;
    _dropDispatcher();
    if (parent == null) return;
    _dispatcher = parent.createChildBackButtonDispatcher()
      ..addCallback(_onSystemBack)
      ..takePriority();
  }

  @override
  void dispose() {
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_onPointer);
    BackLayers.count.removeListener(_onLayers);
    LeaveGuards.asking.removeListener(_scheduleSync);
    _router?.routeInformationProvider.removeListener(_onRoute);
    _router?.routerDelegate.removeListener(_onPage);
    _dropDispatcher();
    // The last shell is gone (the login screen): so is what stood over its
    // pages, a menu of its navigator too, which no observer hears of.
    if (--_mounted == 0) BackLayers.forgetAll();
    super.dispose();
  }

  GoRouter? _router;

  /// Whether the browser history holds the entry of the layers over the page
  /// ([BackHistory]).
  bool _entry = false;

  /// The address of that entry: the page under the layers.
  Uri? _entryUri;

  /// The address of the layers' entry that the program's own navigation took
  /// over ([_onRoute]) while the page has not changed yet: the new page
  /// replaces the entry ([_onPage]). If the program stays on the page (the
  /// shown page is chosen again, as with Ctrl+K on its own page, or a form with
  /// unsaved changes is kept by «Продовжити редагування»), the layers own the
  /// entry again ([_sync]), so it is taken back and «назад» is never spent on
  /// the same page.
  Uri? _handedOver;

  /// The browser «Назад» steps the layers requested themselves: the router's
  /// report of one is not the user's «назад». While one is pending, the layers
  /// push no entry ([_sync]). Otherwise a dialog closed and the next one opened
  /// immediately (a short question, then another) would race the browser: its
  /// «назад» could arrive after the new entry and remove that one instead.
  int _ownBacks = 0;

  /// [_sync] waits for the end of the frame.
  bool _syncing = false;

  /// Runs when the layers over the page change. The browser has one entry while
  /// any layer is open ([_sync] runs after the frame, so a dialog that closes
  /// and the next one that opens in the same frame, as when the drawer gives
  /// way to the palette, keep that one entry). When the last layer is closed
  /// some other way, the entry is taken back, unless the layer closed to go to
  /// another page ([BackLayer.close] `navigates`), whose new address goes over
  /// it.
  ///
  /// When a choice closes a layer and opens a page (a dialog: «Створити на
  /// підставі», the palette), the program goes there in the same frame. The new
  /// address replaces the entry (`Router.neglect`, as `OpenTargetPage` does),
  /// and [_sync] sees that the page changed and takes nothing back: «назад»
  /// from the new page leads to the page under the dialog, not to the same page
  /// again.
  void _onLayers() {
    final history = BackHistory.current;
    if (!history.browser) return;
    final keep = BackLayers.takeKeepEntry();
    if (!BackLayers.any && _entry) {
      if (keep) {
        _entry = false;
        return;
      }
      // After the close and before the frame: the program continues from the
      // close (with the dialog's result) in its own microtask.
      scheduleMicrotask(_neglect);
    }
    _scheduleSync();
  }

  /// Makes the next address the router reports replace the current browser
  /// entry.
  void _neglect() {
    if (!mounted || Router.maybeOf(context) == null) return;
    Router.neglect(context, () {});
  }

  void _scheduleSync() {
    if (_syncing) return;
    _syncing = true;
    SchedulerBinding.instance
      ..addPostFrameCallback((_) {
        _syncing = false;
        _sync();
      })
      ..scheduleFrame();
  }

  /// Brings the browser entry in line with what the layers need now.
  void _sync() {
    if (!mounted) return;
    final history = BackHistory.current;
    final router = _router;
    if (!history.browser || router == null) return;
    final shown = router.routeInformationParser.restoreRouteInformation(
      router.routerDelegate.currentConfiguration,
    );
    if (_handedOver case final left?) {
      if (shown?.uri != left) {
        // The new page took the place of the entry.
        _handedOver = null;
      } else if (LeaveGuards.asking.value > 0) {
        // The form underneath is asking about its unsaved changes: the answer
        // decides.
        return;
      } else {
        // The program stayed on the page: the entry is the layers' again.
        _handedOver = null;
        _entry = true;
      }
    }
    final want = BackLayers.any;
    if (want == _entry) return;
    if (want) {
      // The browser is still going back for the layers closed just before: the
      // entry is pushed once it has ([_onRoute]).
      if (shown == null || _ownBacks > 0) return;
      history.push(shown);
      _entry = true;
      _entryUri = shown.uri;
      return;
    }
    _entry = false;
    // The program went to another page as the layers closed: its address
    // has taken the place of the entry ([_onLayers]).
    if (shown != null && shown.uri != _entryUri) return;
    _ownBacks++;
    history.back();
  }

  /// Runs when the router reports a new address.
  /// * The layers' own «назад» (their entry was taken back): nothing more to
  ///   do.
  /// * The program went to another address (a link, a section's key, a choice
  ///   in a dialog) while the entry was there: the address replaces the entry.
  ///   Dialogs close with their page by themselves, another layer on top is
  ///   closed ([BackLayers.closeForNavigation]), and whatever stays open gets
  ///   an entry over the new page.
  /// * Browser «Назад» over the layers' entry: the top layer closes. A dialog
  ///   is a layer too, so it goes first, and the layers still open get their
  ///   entry again.
  void _onRoute() {
    final value = _router?.routeInformationProvider.value;
    // The app's own `go`, `push` and `pop` carry the router's own state; a
    // browser entry carries whatever was stored in it.
    final fromApp = value?.state is RouteInformationState;
    // The user's «назад» removed the browser entry.
    if (!fromApp) _handedOver = null;
    if (!fromApp && _ownBacks > 0) {
      _ownBacks--;
      // A layer opened while the browser went back gets its entry now.
      if (_ownBacks == 0 && BackLayers.any) _scheduleSync();
      return;
    }
    if (!_entry) return;
    _entry = false;
    if (fromApp) {
      _neglect();
      _handedOver = _entryUri;
      BackLayers.closeForNavigation();
    } else if (BackLayers.closeTop()) {
      // The top layer closed.
    } else if (DialogHost.openCount.value > 0) {
      // A dialog over the layers that is no layer itself (opened with
      // `backLayer: false`).
      unawaited(Navigator.of(context, rootNavigator: true).maybePop());
    } else if (BackLayers.last == null) {
      // The last layer closed a moment ago (Esc or a choice, such as in a «⋮»
      // menu) and the browser had not yet gone back for its entry. The user's
      // «назад» took that entry, so go back once more to the previous page: one
      // «назад», one step, never a «назад» spent on the same page.
      _ownBacks++;
      BackHistory.current.back();
    }
    // Something is still open (a dialog that asks first, a second layer): push
    // the entry again.
    _scheduleSync();
  }

  /// Runs when the pages change. A page that arrives after a question about
  /// unsaved changes replaces the entry handed over to it ([_handedOver]): the
  /// report of its address takes that entry's place.
  void _onPage() {
    final left = _handedOver;
    final router = _router;
    if (left == null || router == null) return;
    final shown = router.routeInformationParser.restoreRouteInformation(
      router.routerDelegate.currentConfiguration,
    );
    if (shown == null || shown.uri == left) return;
    _handedOver = null;
    _neglect();
  }

  void _dropDispatcher() {
    final d = _dispatcher;
    if (d == null) return;
    d.removeCallback(_onSystemBack);
    d.parent.forget(d);
    _dispatcher = null;
  }

  Future<bool> _onSystemBack() {
    // A dialog or a menu is the top: the router closes it. Else the top
    // layer over the page, then the page.
    if (DialogHost.openCount.value == 0 && BackLayers.closeTop()) {
      return SynchronousFuture(true);
    }
    final back = PageBack.ofKeyboard();
    if (back == null) return SynchronousFuture(false);
    unawaited(back());
    return SynchronousFuture(true);
  }

  /// The layers open when a press of the mouse came to the pages, before
  /// anything heard of it: a press past a menu closes the menu.
  int _layersAtPress = 0;

  /// The side button «назад» of the mouse.
  void _onPointer(PointerEvent event) {
    if (event is! PointerDownEvent) return;
    final before = _layersAtPress;
    _layersAtPress = 0;
    if (event.buttons & kBackMouseButton == 0 || BackHistory.current.browser) {
      return;
    }
    // This press means «назад» and nothing else: otherwise the barrier of a
    // menu would treat it, like a press of any button, as a click outside the
    // menu.
    GestureBinding.instance.gestureArena
        .add(event.pointer, _BackPress())
        .resolve(GestureDisposition.accepted);
    // The press itself has closed a menu: that was the «назад».
    if (BackLayers.count.value < before) return;
    final system = Router.maybeOf(context)?.backButtonDispatcher;
    unawaited(system?.invokeCallback(SynchronousFuture(false)));
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final keys = HardwareKeyboard.instance;
    final esc = AppCommands.back.accepts(event, keys);
    final alt = AppCommands.backAlt.accepts(event, keys);
    if (!esc && !alt) return KeyEventResult.ignored;
    // In a text field Esc is the field's (a search, an edit), and Alt+← on
    // a Mac keyboard moves the caret by a word.
    if (_inText && (esc || _wordKeys)) return KeyEventResult.ignored;
    final back = PageBack.ofKeyboard();
    if (back == null) return KeyEventResult.ignored;
    unawaited(back());
    return KeyEventResult.handled;
  }

  static bool get _inText =>
      FocusManager.instance.primaryFocus?.context
          ?.findAncestorWidgetOfExactType<EditableText>() !=
      null;

  /// Alt+← moves by a word in a text field of Apple.
  static bool get _wordKeys => switch (defaultTargetPlatform) {
    TargetPlatform.macOS || TargetPlatform.iOS => true,
    _ => false,
  };

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    includeSemantics: false,
    onKeyEvent: _onKey,
    child: Listener(
      behavior: HitTestBehavior.translucent,
      onPointerDown: (_) => _layersAtPress = BackLayers.count.value,
      child: widget.child,
    ),
  );
}

/// Claims a press for itself in the gesture arena.
class _BackPress extends GestureArenaMember {
  @override
  void acceptGesture(int pointer) {}

  @override
  void rejectGesture(int pointer) {}
}
