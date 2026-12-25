import 'virno.dart';
import 'ds_theme_spec.dart';
import 'evening.dart';
import 'inkwell.dart';
import 'treasury.dart';

export 'virno.dart';
export 'ds_theme_spec.dart';
export 'evening.dart';
export 'inkwell.dart';
export 'treasury.dart';

/// The registry of client themes: the only place where they are listed.
/// `AppThemeVariant` names each of them, in this order; the theme switch shows
/// them all.
abstract final class DsThemes {
  /// «virno», the default: the brand book as it is. Paper, white sheets, ink.
  static const virno = VirnoTheme.spec;

  /// «Біла»: the page is white too, the side panel is light.
  static const treasury = TreasuryTheme.spec;

  /// «Темна»: the brand book on ink.
  static const evening = EveningTheme.spec;

  /// «Контраст»: black on white with dark lines, for poor sight.
  static const inkwell = InkwellTheme.spec;

  /// Every theme, the default first.
  static const all = <DsThemeSpec>[virno, treasury, evening, inkwell];
}
