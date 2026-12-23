/// Installing the web client as an app: what the «Встановити застосунок» item
/// of the `⋮` menu does in this browser, and the installation itself.
///
/// The web part (`pwa_install_web.dart`) reads what
/// `engine/app/web/flutter_bootstrap.js` stores: the `beforeinstallprompt` of
/// Chrome, Edge and Samsung Internet, which may fire before the client starts.
/// The native build has nothing to install (`pwa_install_io.dart`).
library;

import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import 'install_instructions_dialog/install_instructions_dialog.dart';
import 'pwa_install_io.dart'
    if (dart.library.js_interop) 'pwa_install_web.dart';

/// What «Встановити застосунок» does here.
enum PwaInstallOffer {
  /// No menu item: the native build; the program already opened as an app
  /// (`display-mode: standalone` and related modes, `navigator.standalone` of
  /// iOS); a page that cannot be installed (HTTP from anywhere but
  /// `localhost`); a browser that has offered nothing (already installed,
  /// Firefox on a desktop).
  none,

  /// The browser's own installation window (`beforeinstallprompt`):
  /// Chrome, Edge, Samsung Internet.
  prompt,

  /// iPhone and iPad: the browser has no install prompt, so the item shows how
  /// to add the program to the home screen by hand.
  homeScreenSteps,
}

/// Installation in this browser. [offer] is read when the menu opens, because
/// the browser may offer installation after the page starts and withdraws the
/// offer once it is used or the program is installed.
abstract class PwaInstall {
  const PwaInstall();

  PwaInstallOffer get offer;

  /// Shows the browser's installation window ([PwaInstallOffer.prompt]);
  /// `true` when the user installed. The window is shown once per offer.
  Future<bool> prompt();
}

/// [PwaInstall] of this platform; tests override it with a fake.
final pwaInstallProvider = Provider<PwaInstall>((ref) => platformPwaInstall());

/// Does what «Встановити застосунок» does for [offer]: the browser's
/// window, or the steps for the home screen of an iPhone and an iPad.
Future<void> installApp(BuildContext context, PwaInstall install) async {
  switch (install.offer) {
    case PwaInstallOffer.prompt:
      await install.prompt();
    case PwaInstallOffer.homeScreenSteps:
      await showInstallInstructions(context);
    case PwaInstallOffer.none:
      break;
  }
}
