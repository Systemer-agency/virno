import 'dart:io' show Platform;

import 'input_mode.dart';

/// A native build: a touch mode on Android and iOS, the pointer on the desktop.
/// It asks for the operating system the program runs on, not
/// `defaultTargetPlatform`: that one sets the look of the widgets (Android in
/// every widget test), not the device.
InputMode platformInputMode() =>
    Platform.isAndroid || Platform.isIOS ? InputMode.touch : InputMode.pointer;

/// A native build sees every press in the root `Listener`, so there is nothing
/// else to watch ([PlatformPresses]). Returns the function that stops watching.
void Function() watchPlatformPresses({
  required void Function(InputMode mode) onPress,
  required void Function(InputMode mode, Duration held) onRelease,
}) => () {};
