import 'pwa_install.dart';

/// The native build is already a program, so there is nothing to install.
PwaInstall platformPwaInstall() => const _NativeBuild();

class _NativeBuild extends PwaInstall {
  const _NativeBuild();

  @override
  PwaInstallOffer get offer => PwaInstallOffer.none;

  @override
  Future<bool> prompt() async => false;
}
