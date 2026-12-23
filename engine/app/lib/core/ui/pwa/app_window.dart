/// The window the web client runs in: the device family, and whether the
/// program is opened as an app (an installed PWA) or in a browser tab. These
/// two facts determine what the window can do with a PDF, a printout and a
/// file, so printing and saving files ask [AppWindow], and tests supply the
/// window they need.
///
/// The web part (`app_window_web.dart`) reads them from the browser; the native
/// build is a desktop program and never asks (`app_window_io.dart`).
library;

export 'app_window_io.dart' if (dart.library.js_interop) 'app_window_web.dart';

/// The device family, according to how its browser handles files.
enum AppDevice {
  /// A desktop browser (Chrome, Edge, Firefox, Safari of a Mac).
  desktop,

  /// iPhone, iPod and iPad: every browser there is WebKit.
  ios,

  /// Android: Chrome, Samsung Internet, Firefox.
  android,
}

/// Where the web client runs and what that window can do with files.
final class AppWindow {
  const AppWindow({required this.device, this.standalone = false});

  /// A tab of a desktop browser.
  static const desktopTab = AppWindow(device: AppDevice.desktop);

  final AppDevice device;

  /// Opened as an app: an installed PWA (`display-mode: standalone` and its
  /// kin, `navigator.standalone` of iOS), with no address bar, «Back» or
  /// print item of a browser.
  final bool standalone;

  /// An installed PWA on an iPhone or an iPad.
  bool get iosApp => device == AppDevice.ios && standalone;

  /// Whether `window.print()` shows the print dialog. It does not in an iOS app
  /// window: there it does nothing, with no dialog and no `beforeprint`.
  bool get printDialog => !iosApp;

  /// Whether `<a download>` saves a file. It does not in an iOS app window,
  /// where the download does nothing or leaves no way back (WebKit bugs 290847,
  /// 236943); there a file goes to «Поділитися» or to the system viewer.
  bool get downloads => !iosApp;

  /// Whether a `blob:` PDF in a new tab is shown by a viewer: a desktop
  /// browser's PDF viewer, Safari's on iOS, or the system viewer with «Готово»
  /// from an iOS app window (the address is outside the manifest scope). Chrome
  /// on Android sends a PDF to its downloads instead and may leave an empty
  /// tab, so there the PDF is downloaded under its name.
  bool get pdfTab => device != AppDevice.android;

  /// A PDF in a frame of the page shows all its pages with zoom and print:
  /// desktop browsers only. Safari on iOS draws the first page as a
  /// picture, Chrome on Android shows a broken page.
  bool get pdfFrame => device == AppDevice.desktop;

  @override
  bool operator ==(Object other) =>
      other is AppWindow &&
      other.device == device &&
      other.standalone == standalone;

  @override
  int get hashCode => Object.hash(device, standalone);

  @override
  String toString() =>
      'AppWindow(${device.name}${standalone ? ', standalone' : ''})';
}
