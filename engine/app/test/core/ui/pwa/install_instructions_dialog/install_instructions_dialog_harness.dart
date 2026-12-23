// Harness of «Встановити застосунок» on an iPhone and an iPad
// (`InstallInstructionsDialog`) and a fake of this browser's installation
// (`PwaInstall`).
import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/pwa/install_instructions_dialog/install_instructions_dialog.dart';
import 'package:oblik/core/ui/pwa/pwa_install.dart';

import '../../../../harness_core/harness.dart';

class InstallInstructionsDialogHarness extends Harness {
  InstallInstructionsDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<InstallInstructionsDialogHarness>(
    'інструкція «Встановити застосунок»',
    _isDialog,
    InstallInstructionsDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is InstallInstructionsDialog;

  AppDialogHarness get dialog => first(AppDialogHarness.kind);

  /// The picture of Safari's «Поділитися» button.
  WidgetHarness get shareIcon =>
      byKey(WidgetHarness.kind, const Key('install-instructions-share'));

  /// «Закрити».
  Future<void> close() => dialog.dismiss();
}

/// A fake of the browser's installation: it offers what [offer] says and
/// records the installation windows it was asked to show. The window «installs»
/// ([accept]), and the offer is used up, as in Chrome.
class FakePwaInstall extends PwaInstall {
  FakePwaInstall(this.offer, {this.accept = true});

  @override
  PwaInstallOffer offer;

  final bool accept;

  /// How many times the browser's window was shown.
  int prompts = 0;

  @override
  Future<bool> prompt() async {
    prompts++;
    offer = PwaInstallOffer.none;
    return accept;
  }

  Override get providerOverride => pwaInstallProvider.overrideWithValue(this);
}
