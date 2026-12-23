// The host side of `flutter drive` for `integration_test/` in the browser
// (`tool/e2e.sh web`, `engine/app/tool/e2e.sh web`).
import 'package:integration_test/integration_test_driver.dart';

Future<void> main() => integrationDriver();
