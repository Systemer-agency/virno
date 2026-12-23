import 'diagnostics_store.dart';

/// The desktop client stores nothing, as it has no page to reload.
DiagnosticsStore? sessionDiagnosticsStore() => null;

/// No navigation timing outside a browser.
LoadTiming? navigationTiming() => null;

/// No page that came from another one outside a browser.
String? pageReferrer() => null;
