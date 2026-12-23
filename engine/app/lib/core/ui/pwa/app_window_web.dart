import 'dart:js_interop';

import 'package:web/web.dart' as web;

import 'app_window.dart';

/// `navigator.standalone`: Safari on iOS and iPadOS sets it when the page is
/// opened from the home screen.
@JS('navigator.standalone')
external bool? get _iosStandalone;

/// Reads this page's window each time, because Chrome on a desktop can move a
/// tab into an app window without reloading it.
AppWindow probeAppWindow() =>
    AppWindow(device: _device(), standalone: _standalone());

/// The page is open as an app, not in a tab of the browser.
bool _standalone() =>
    const [
      'standalone',
      'fullscreen',
      'minimal-ui',
      'window-controls-overlay',
    ].any((m) => web.window.matchMedia('(display-mode: $m)').matches) ||
    (_iosStandalone ?? false);

/// iPhone, iPod and iPad (iPadOS requests desktop pages and reports itself as a
/// Mac, but with a touch screen), then Android.
AppDevice _device() {
  final navigator = web.window.navigator;
  final agent = navigator.userAgent;
  if (RegExp('iPhone|iPad|iPod').hasMatch(agent) ||
      (navigator.platform == 'MacIntel' && navigator.maxTouchPoints > 1)) {
    return AppDevice.ios;
  }
  if (agent.contains('Android')) return AppDevice.android;
  return AppDevice.desktop;
}
