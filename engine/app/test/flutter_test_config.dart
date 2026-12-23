// Runs before every test file of `test/`.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/actions/page_back_keys/page_back_keys.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

Future<void> testExecutable(FutureOr<void> Function() testMain) async {
  // Every WidgetTester tap is a touch; desktop tests tap too and stay in the
  // mouse-and-keyboard mode. A test's finger is `Harness.touch()`
  // (test/harness_core/core.dart, HarnessFinger).
  InputModeScope.fingersSwitchMode = false;
  // The «назад» layers are static: a test that ends with a menu or a dialog
  // open would leave its layer to the next test in the file (its route is
  // removed with the tree, and no observer is notified).
  tearDown(BackLayers.reset);
  await testMain();
}
