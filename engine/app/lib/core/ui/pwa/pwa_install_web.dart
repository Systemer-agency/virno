import 'dart:js_interop';

import 'package:web/web.dart' as web;

import 'app_window.dart';
import 'pwa_install.dart';

/// Web: the offer of the browser `engine/app/web/flutter_bootstrap.js` keeps.
PwaInstall platformPwaInstall() => const _Browser();

/// `window.oblikPwa` of `engine/app/web/flutter_bootstrap.js`.
@JS('oblikPwa')
external _OblikPwa? get _oblikPwa;

extension type _OblikPwa._(JSObject _) implements JSObject {
  /// The `beforeinstallprompt` event, until it is used.
  external _InstallPrompt? installPrompt;

  /// `appinstalled` came: installed from this tab.
  external bool? get installed;
}

/// `BeforeInstallPromptEvent` (Chrome, Edge, Samsung Internet).
extension type _InstallPrompt._(JSObject _) implements JSObject {
  external JSPromise<JSAny?> prompt();
  external JSPromise<_InstallChoice> get userChoice;
}

extension type _InstallChoice._(JSObject _) implements JSObject {
  /// `accepted` or `dismissed`.
  external String get outcome;
}

class _Browser extends PwaInstall {
  const _Browser();

  @override
  PwaInstallOffer get offer {
    // Browsers install only from HTTPS or `localhost`.
    final window = probeAppWindow();
    if (!web.window.isSecureContext || window.standalone) {
      return PwaInstallOffer.none;
    }
    final pwa = _oblikPwa;
    if (pwa?.installed ?? false) return PwaInstallOffer.none;
    if (pwa?.installPrompt != null) return PwaInstallOffer.prompt;
    if (window.device == AppDevice.ios) {
      return PwaInstallOffer.homeScreenSteps;
    }
    return PwaInstallOffer.none;
  }

  @override
  Future<bool> prompt() async {
    final pwa = _oblikPwa;
    final event = pwa?.installPrompt;
    if (pwa == null || event == null) return false;
    // An event shows its window once; the browser sends a new one when it
    // offers the installation again.
    pwa.installPrompt = null;
    await event.prompt().toDart;
    final choice = await event.userChoice.toDart;
    return choice.outcome == 'accepted';
  }
}
