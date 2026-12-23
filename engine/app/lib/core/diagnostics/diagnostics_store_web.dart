import 'dart:js_interop';

import 'package:web/web.dart' as web;

import 'diagnostics_store.dart';

/// The key of the diagnostics in the tab's `sessionStorage`.
const _key = 'oblik.diagnostics';

/// `sessionStorage` of the tab; `null` when the browser refuses it.
DiagnosticsStore? sessionDiagnosticsStore() {
  try {
    web.window.sessionStorage.length;
    return _SessionStore();
  } on Object {
    return null;
  }
}

class _SessionStore implements DiagnosticsStore {
  @override
  String? read() {
    try {
      return web.window.sessionStorage.getItem(_key);
    } on Object {
      return null;
    }
  }

  @override
  void write(String text) {
    try {
      web.window.sessionStorage.setItem(_key, text);
    } on Object {
      // Full or refused: the report of this page still has the memory.
    }
  }

  @override
  void onLeave(void Function() flush) {
    web.window.addEventListener('pagehide', ((web.Event _) => flush()).toJS);
  }
}

/// The page's navigation timing (`PerformanceNavigationTiming`) and the current
/// time, in milliseconds since navigation start.
LoadTiming? navigationTiming() {
  try {
    final perf = web.window.performance;
    final entries = perf.getEntriesByType('navigation').toDart;
    final now = perf.now().round();
    if (entries.isEmpty) return {'nowMs': now};
    final n = entries.first as web.PerformanceNavigationTiming;
    return {
      'navigation': n.type,
      'responseEndMs': n.responseEnd.round(),
      'domContentLoadedMs': n.domContentLoadedEventEnd.round(),
      'loadEventEndMs': n.loadEventEnd.round(),
      'transferBytes': n.transferSize,
      'nowMs': now,
    };
  } on Object {
    return null;
  }
}

/// The host of the page that opened this one (`document.referrer`:
/// `example.com` for the buttons of the site); `null` if there is none or it is
/// not a web page. Only the host: the browser gives another site nothing more.
String? pageReferrer() {
  try {
    final r = web.document.referrer;
    if (r.isEmpty) return null;
    final host = Uri.tryParse(r)?.host.toLowerCase();
    return host == null || host.isEmpty ? null : host;
  } on Object {
    return null;
  }
}
