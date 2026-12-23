import 'dart:js_interop';

import 'package:flutter/painting.dart';
import 'package:web/web.dart' as web;

/// Web: the `env(safe-area-inset-*)` insets (the cut-out and bottom bar of an
/// iPhone, the gesture bar of an Android phone drawn edge to edge), read from a
/// hidden element padded by them, and read again on every `resize` and
/// `orientationchange`. Returns a function that stops watching.
///
/// The insets are non-zero only when the page is drawn under them. Flutter's
/// engine replaces the `<meta name="viewport">` of `index.html` with its own,
/// without `viewport-fit=cover` (`FullPageEmbeddingStrategy` of Flutter 3.47),
/// so it is added to the engine's tag here.
void Function() watchSafeArea(void Function(EdgeInsets insets) onChange) {
  _coverViewport();
  final probe = web.document.createElement('div') as web.HTMLElement
    ..id = 'oblik-safe-area'
    ..setAttribute('aria-hidden', 'true');
  probe.style.cssText =
      'position:fixed;top:0;left:0;width:0;height:0;'
      'visibility:hidden;pointer-events:none;'
      'padding:env(safe-area-inset-top,0px) env(safe-area-inset-right,0px) '
      'env(safe-area-inset-bottom,0px) env(safe-area-inset-left,0px)';
  web.document.body?.append(probe);
  EdgeInsets? last;
  void read() {
    final style = web.window.getComputedStyle(probe);
    double px(String value) =>
        double.tryParse(value.replaceAll('px', '').trim()) ?? 0;
    final insets = EdgeInsets.fromLTRB(
      px(style.paddingLeft),
      px(style.paddingTop),
      px(style.paddingRight),
      px(style.paddingBottom),
    );
    if (insets == last) return;
    last = insets;
    onChange(insets);
  }

  final listener = ((web.Event _) => read()).toJS;
  web.window.addEventListener('resize', listener);
  web.window.addEventListener('orientationchange', listener);
  read();
  return () {
    web.window.removeEventListener('resize', listener);
    web.window.removeEventListener('orientationchange', listener);
    probe.remove();
  };
}

/// `viewport-fit=cover` on the viewport tag the engine put on the page.
void _coverViewport() {
  final meta = web.document.querySelector('meta[name="viewport"]');
  if (meta == null) return;
  final content = meta.getAttribute('content') ?? '';
  if (content.contains('viewport-fit')) return;
  meta.setAttribute(
    'content',
    content.isEmpty ? 'viewport-fit=cover' : '$content, viewport-fit=cover',
  );
}

/// Web: sets [color] on `<meta name="theme-color">` (the title bar of an
/// installed web app on the desktop, the status bar of Android) and on the
/// background of the page (iOS 26 colours its status bar by it).
void setWindowColor(Color color) {
  final hex =
      '#${(color.toARGB32() & 0xFFFFFF).toRadixString(16).padLeft(6, '0')}';
  var meta = web.document.querySelector('meta[name="theme-color"]');
  if (meta == null) {
    meta = web.document.createElement('meta')
      ..setAttribute('name', 'theme-color');
    web.document.head?.append(meta);
  }
  meta.setAttribute('content', hex);
  web.document.body?.style.backgroundColor = hex;
}
