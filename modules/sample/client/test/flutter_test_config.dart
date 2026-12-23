// The tests of this package run under the configuration of the client
// `oblik` (engine/app/test/flutter_test_config.dart), and its test support reads
// its files (`meta/`) from engine/app/test/support, not from the folder these tests
// run in.
import 'dart:async';

import '../../../../engine/app/test/flutter_test_config.dart' as oblik;
import '../../../../engine/app/test/support/support_dir.dart';

Future<void> testExecutable(FutureOr<void> Function() testMain) {
  supportDir = '../../../engine/app/test/support';
  return oblik.testExecutable(testMain);
}
