import 'chekchek.dart';
import 'ds_theme_spec.dart';
import 'evening.dart';
import 'inkwell.dart';
import 'treasury.dart';

export 'chekchek.dart';
export 'ds_theme_spec.dart';
export 'evening.dart';
export 'inkwell.dart';
export 'treasury.dart';

/// The registry of client themes: the only place where they are listed.
/// `AppThemeVariant` names each of them, in this order; the theme switch shows
/// them all.
abstract final class DsThemes {
  /// «chek chek», the default, follows the identity of the product: a neutral
  /// light base, burgundy buttons and links, a paprika focus, big rounded
  /// corners, Inter Tight in the headings.
  static const chekchek = ChekchekTheme.spec;

  /// «Скарбниця»: a banking ledger, a navy menu, ruled grids.
  static const treasury = TreasuryTheme.spec;

  /// «Вечірня», the dark one (the colours of Monokai).
  static const evening = EveningTheme.spec;

  /// «Каламар», the ledger book: ivory paper, blue-grey rules, two inks.
  static const inkwell = InkwellTheme.spec;

  /// Every theme, the default first.
  static const all = <DsThemeSpec>[chekchek, treasury, evening, inkwell];
}
