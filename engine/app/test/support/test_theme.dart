// The theme in which the whole test suite is drawn:
// `flutter test --dart-define=OBLIK_TEST_THEME=<код>`, «chek chek» by default;
// `themes.mk` runs the suite once per theme. The test checks are relative to
// the scheme and the roles of the theme, so the suite passes in every theme as
// it is; a test about one theme names it.
import 'package:oblik/core/theme/app_theme.dart';

/// The code given by `--dart-define=OBLIK_TEST_THEME`.
const testThemeCode = String.fromEnvironment(
  'OBLIK_TEST_THEME',
  defaultValue: 'chekchek',
);

/// The suite's theme; a code that matches no theme fails immediately instead of
/// testing the default under another name.
final AppThemeVariant testThemeVariant = AppThemeVariant.values.firstWhere(
  (v) => v.name == testThemeCode,
  orElse: () => throw ArgumentError.value(
    testThemeCode,
    'OBLIK_TEST_THEME',
    'немає такої теми; є: '
        '${AppThemeVariant.values.map((v) => v.name).join(', ')}',
  ),
);
