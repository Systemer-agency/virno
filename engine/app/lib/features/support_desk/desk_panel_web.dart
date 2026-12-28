import 'dart:js_interop';
import 'dart:ui' show Color, PlatformDispatcher;

import 'package:flutter/foundation.dart';
import 'package:web/web.dart' as web;

import '../../core/ui/ds/tokens/ds_tokens.dart';
import 'desk_address.dart';
import 'desk_keys.dart';
import 'desk_panel.dart';

DeskPanel platformDeskPanel() {
  final panel = _WebPanel();
  DeskKeys().install(
    PlatformDispatcher.instance,
    () => panel._within(web.document.activeElement),
  );
  return panel;
}

/// Web: a side panel over the canvas, the whole window on a phone.
class _WebPanel extends DeskPanel {
  web.HTMLElement? _root;
  web.HTMLIFrameElement? _frame;

  /// The origin of the page: the only one the program writes to and hears.
  String _origin = '';
  bool _dark = false;
  VoidCallback? _onLeft;
  ValueChanged<Object?>? _onPageMessage;

  /// Where [wait] and [warn] write. It stands there empty from the start: a
  /// screen reader reads what appears in it, not the whole of it appearing.
  web.HTMLElement? _status;
  web.HTMLElement? _retry;

  static const _id = 'oblik-support-desk';

  /// The class of the panel while words stand instead of the page. The page is
  /// not `display: none` then: it goes on loading.
  static const _covered = 'covered';

  /// Under the window of a file offer (`file_saver_web.dart`), which asks for a
  /// tap now.
  static const _zIndex = 2147483000;

  static const _width = 420;

  @override
  bool get embeds => true;

  @override
  bool get alive => _root != null;

  @override
  bool get shown => alive && _root?.style.display != 'none';

  @override
  void open(
    String address,
    DeskPanelLook look, {
    required VoidCallback onLeft,
    required ValueChanged<Object?> onMessage,
  }) {
    destroy();
    _onLeft = onLeft;
    _onPageMessage = onMessage;
    final root = web.HTMLDivElement()
      ..id = _id
      ..tabIndex = -1
      ..setAttribute('role', 'dialog')
      ..setAttribute('aria-label', supportTitle);
    final frame = web.HTMLIFrameElement()
      ..title = supportTitle
      // The voice and screen messages of the desk; «Скопіювати».
      ..allow = 'microphone; display-capture; clipboard-write'
      // The path of the program names documents: only the origin goes out.
      ..referrerPolicy = 'strict-origin'
      // Before the address: a frame is bound by what it had when it loaded.
      ..setAttribute('sandbox', supportSandbox)
      // It has something to show, be it an error page of the support. Words of
      // [warn] stay: only a page that starts takes them away.
      ..onload = ((web.Event _) {
        if (_retry == null) unwarn();
      }).toJS
      ..src = address;
    final status = web.HTMLDivElement()..setAttribute('role', 'status');
    root
      ..append(web.HTMLStyleElement()..textContent = _css)
      ..append(_bar())
      ..append(status)
      ..append(frame);
    // The engine follows the pointer on `window`: without this, what lies under
    // the panel lights up and shows its tooltip.
    root.addEventListener(
      'pointermove',
      ((web.Event e) => e.stopPropagation()).toJS,
    );
    root.addEventListener('keydown', _onKey.toJS);
    _root = root;
    _frame = frame;
    _status = status;
    _origin = Uri.parse(address).origin;
    paint(look);
    web.document.body?.append(root);
    wait();
    for (final MapEntry(key: type, value: listener) in _listeners.entries) {
      web.window.addEventListener(
        type,
        listener,
        web.AddEventListenerOptions(capture: true, passive: true),
      );
    }
    _focusBar();
  }

  /// Keys typed in the frame stay in its own document. Those of the bar also
  /// pass the engine, which listens on `window` before anything here:
  /// [DeskKeys] keeps them from the program.
  void _onKey(web.KeyboardEvent event) {
    if (event.key != 'Escape' || event.isComposing) return;
    event
      ..preventDefault()
      ..stopPropagation();
    close();
  }

  /// Another tab or frame may write to this window too.
  void _onMessage(web.MessageEvent event) {
    if (event.origin != _origin) return;
    if (!(event.source?.strictEquals(_frame?.contentWindow).toDart ?? false)) {
      return;
    }
    _onPageMessage?.call(event.data.dartify());
  }

  @override
  void wait() {
    unwarn();
    _status?.append(web.HTMLParagraphElement()..textContent = supportWaitText);
    _root?.classList.add(_covered);
  }

  @override
  void warn(Uri page, {required VoidCallback onRetry}) {
    unwarn();
    final link = web.HTMLAnchorElement()
      ..href = '$page'
      ..target = '_blank'
      ..rel = 'noopener'
      ..textContent = supportTabText;
    _status?.append(
      web.HTMLParagraphElement()
        ..append(web.Text('$supportSilentText '))
        ..append(link),
    );
    final retry = web.HTMLButtonElement()
      ..type = 'button'
      ..className = 'retry'
      ..textContent = supportRetryText
      ..onclick = ((web.MouseEvent _) => onRetry()).toJS;
    _status?.after(retry);
    _retry = retry;
    _root?.classList.add(_covered);
  }

  @override
  void unwarn() {
    final focused = web.document.activeElement;
    final held =
        (_retry?.contains(focused) ?? false) ||
        (_status?.contains(focused) ?? false);
    _status?.textContent = '';
    _retry?.remove();
    _retry = null;
    _root?.classList.remove(_covered);
    // The keyboard was on what is gone: it stays in the panel.
    if (held) _root?.focus(web.FocusOptions(preventScroll: true));
  }

  void _tellTheme() => _frame?.contentWindow?.postMessage(
    supportThemeMessage(dark: _dark).jsify(),
    _origin.toJS,
  );

  /// No link to the page here: its address is signed for the person, and a tab
  /// would leave it in the history of the browser for whoever sits down next.
  /// The link of [warn] is the address without a signature.
  web.HTMLElement _bar() {
    final title = web.HTMLDivElement()
      ..className = 'title'
      ..textContent = supportTitle;
    final button = web.HTMLButtonElement()
      ..type = 'button'
      ..className = 'button'
      ..title = supportCloseText
      ..setAttribute('aria-label', supportCloseText)
      ..append(_icon('M5 5L19 19M19 5L5 19'))
      ..onclick = ((web.MouseEvent _) => close()).toJS;
    return web.HTMLDivElement()
      ..className = 'bar'
      ..append(title)
      ..append(button);
  }

  /// `DsIcons.close` as `tool/ui_icons.py` draws it.
  static web.Element _icon(String path) {
    const ns = 'http://www.w3.org/2000/svg';
    return web.document.createElementNS(ns, 'svg')
      ..setAttribute('viewBox', '0 0 24 24')
      ..setAttribute('aria-hidden', 'true')
      ..append(
        web.document.createElementNS(ns, 'path')..setAttribute('d', path),
      );
  }

  /// The panel itself takes the focus: a screen reader names it, Esc closes it,
  /// Tab goes on to the bar and into the page.
  void _focusBar() {
    _root?.focus(web.FocusOptions(preventScroll: true));
    _shownAt = web.window.performance.now();
    _holds = true;
  }

  bool _holdsKeyboard = false;

  /// While the DOM focus is in the panel, the view of the engine is `inert`:
  /// nothing in it can take the focus. The framework would take it at once: the
  /// menu that opened the panel gives the focus back when it closes, and a
  /// dialog or a form takes back a focus that went elsewhere
  /// (`DialogHost`, `PageFrame`), so nobody could type to the support over them.
  /// An inert view gets no presses either, so it wakes up as soon as the mouse
  /// comes back over the program ([_onPointer]).
  set _holds(bool holds) {
    if (holds == _holdsKeyboard) return;
    _holdsKeyboard = holds;
    _view?.toggleAttribute('inert', holds);
  }

  static web.HTMLElement? get _view =>
      web.document.querySelector('flutter-view') as web.HTMLElement?;

  bool _within(web.EventTarget? target) =>
      target != null &&
      target.isA<web.Node>() &&
      (_root?.contains(target as web.Node) ?? false);

  /// The DOM focus came into the panel or left it. A click into the frame gives
  /// the page no `focusin`, only a `blur` of the window, with the frame already
  /// active.
  void _onFocus(web.Event _) => _holds = _within(web.document.activeElement);

  /// How long the program finishes what opened the panel (ms): a mouse that
  /// only trembles over it meanwhile does not wake the view up.
  static const _settles = 500;
  double _shownAt = 0;

  /// The pointer over the program or back over the panel. A finger has no way
  /// over the program before it presses, so on a tablet the first tap beside the
  /// panel only leaves it.
  void _onPointer(web.PointerEvent event) {
    if (_within(event.target)) {
      _onFocus(event);
    } else if (event.type == 'pointerdown') {
      if (_within(web.document.activeElement)) _return();
      _holds = false;
    } else if (web.window.performance.now() - _shownAt > _settles) {
      _holds = false;
    }
  }

  /// The keyboard goes back to the program. The view first: the engine then
  /// tells the framework that it has the keyboard again, and [_onLeft] chooses
  /// the field. Also for a press on the program: a dialog may have asked for its
  /// field while the view was inert, and the framework, sure that the field has
  /// the keyboard, does nothing more when it is clicked.
  void _return() {
    _holds = false;
    _view?.focus(web.FocusOptions(preventScroll: true));
    _onLeft?.call();
  }

  /// What the panel listens to on the window while it is loaded.
  late final _listeners = {
    'focusin': _onFocus.toJS,
    'blur': _onFocus.toJS,
    'pointerover': _onPointer.toJS,
    'pointermove': _onPointer.toJS,
    'pointerdown': _onPointer.toJS,
    'message': _onMessage.toJS,
  };

  @override
  void show() {
    _root?.style.display = '';
    _focusBar();
  }

  @override
  void close() {
    final root = _root;
    if (root == null) return;
    root.style.display = 'none';
    _return();
  }

  @override
  void hide() {
    if (!shown) return;
    final held = _within(web.document.activeElement);
    _root?.style.display = 'none';
    _holds = false;
    // The view hears the keys again; what takes them is up to the program.
    if (held) _view?.focus(web.FocusOptions(preventScroll: true));
  }

  @override
  void destroy() {
    if (_root == null) return;
    for (final MapEntry(key: type, value: listener) in _listeners.entries) {
      web.window.removeEventListener(
        type,
        listener,
        web.EventListenerOptions(capture: true),
      );
    }
    _holds = false;
    _root?.remove();
    _root = null;
    _frame = null;
    _onLeft = null;
    _onPageMessage = null;
    _status = null;
    _retry = null;
  }

  @override
  void paint(DeskPanelLook look) {
    final style = _root?.style;
    if (style == null) return;
    void set(String name, Color color) =>
        style.setProperty('--$name', _hex(color));
    set('surface', look.surface);
    set('ink', look.ink);
    set('muted', look.muted);
    set('line', look.line);
    set('hover', look.hover);
    set('focus', look.focus);
    style.setProperty('--radius', '${look.radius}px');
    style.setProperty('color-scheme', look.dark ? 'dark' : 'light');
    _dark = look.dark;
    _tellTheme();
  }

  static String _hex(Color color) =>
      '#${(color.toARGB32() & 0xFFFFFF).toRadixString(16).padLeft(6, '0')}';

  static final _css =
      '''
#$_id {
  position: fixed; inset: 0 0 0 auto; z-index: $_zIndex;
  width: ${_width}px; box-sizing: border-box;
  display: flex; flex-direction: column;
  padding: env(safe-area-inset-top, 0px) env(safe-area-inset-right, 0px)
    env(safe-area-inset-bottom, 0px) 0;
  background: var(--surface); color: var(--ink);
  border-left: ${DsLine.rule}px solid var(--ink); outline: none;
  font: 15px/1.4 -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
}
#$_id .bar {
  flex: none; display: flex; align-items: center; gap: 4px;
  height: ${DsSize.topBar}px; padding: 0 4px 0 16px;
  border-bottom: ${DsLine.rule}px solid var(--line);
}
#$_id .title { flex: 1; font-weight: 700; }
#$_id .button {
  display: flex; align-items: center; justify-content: center;
  width: 40px; height: 40px; padding: 0; border: 0; border-radius: var(--radius);
  background: none; color: var(--muted); cursor: pointer;
}
#$_id .button:hover { background: var(--hover); color: var(--ink); }
#$_id p { margin: 0; padding: 12px 16px 0; }
#$_id a { color: inherit; }
#$_id .retry {
  flex: none; align-self: flex-start; height: ${DsSize.button}px;
  margin: 12px 16px; padding: 0 16px; cursor: pointer;
  border: ${DsLine.rule}px solid var(--ink); border-radius: var(--radius);
  background: none; color: inherit; font: inherit; font-weight: 600;
}
#$_id .retry:hover { background: var(--hover); }
#$_id :is(button, a):focus-visible {
  outline: ${DsLine.focus}px solid var(--focus); outline-offset: -${DsLine.focus}px;
}
#$_id svg {
  width: ${DsSize.iconMd}px; height: ${DsSize.iconMd}px;
  fill: none; stroke: currentColor; stroke-width: 2;
}
#$_id iframe { flex: 1; width: 100%; min-height: 0; border: 0; }
#$_id.$_covered iframe { visibility: hidden; }
@media (max-width: ${DsBreakpoint.phone - 0.02}px) {
  #$_id {
    inset: 0; width: auto; border-left: 0;
    padding-left: env(safe-area-inset-left, 0px);
  }
}
''';
}
