import 'app_window.dart';

/// The native build is a desktop program, never a page of a browser.
AppWindow probeAppWindow() => AppWindow.desktopTab;
