import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../providers.dart';
import '../storage/key_value_store.dart';
import '../ui/ds/themes/ds_themes.dart';

/// The client theme («Адміністрування → Налаштування інтерфейсу»): the colours
/// and shapes of what is drawn. Sizes, density, layout and keys are the same in
/// every theme («Теми й кольорові ролі»).
///
/// One value per theme of the registry ([DsThemes.all], in its order). The
/// [name] is the code stored on this computer (`ui.theme`) and the code of the
/// theme ([DsThemeSpec.code]).
enum AppThemeVariant {
  /// The brand book and the default theme: paper, white sheets, ink.
  virno(DsThemes.virno),

  /// «Біла»: a white page and a light side panel.
  treasury(DsThemes.treasury),

  /// «Темна»: the brand book on ink.
  evening(DsThemes.evening),

  /// «Контраст»: black on white with dark lines, for poor sight.
  inkwell(DsThemes.inkwell);

  const AppThemeVariant(this.spec);

  /// The theme as data.
  final DsThemeSpec spec;

  /// Name in the interface.
  String get label => spec.label;

  /// One sentence about the look, under the theme switch.
  String get description => spec.description;

  /// The theme of a computer that has chosen none: «virno», a neutral theme
  /// that suits most people.
  static const byDefault = virno;

  /// The variant stored as [name]; [byDefault] if nothing or something unknown
  /// is stored. That includes variants an older client wrote that this one no
  /// longer has: «Класична», «Сучасна» and «Затишна».
  static AppThemeVariant parse(String? stored) =>
      values.where((v) => v.name == stored).firstOrNull ?? byDefault;
}

/// The chosen theme. It is kept in this computer's local store, not in the
/// database, because the login screen and its list of databases are drawn
/// before any database is open.
final themeVariantProvider =
    NotifierProvider<ThemeVariantNotifier, AppThemeVariant>(
      ThemeVariantNotifier.new,
    );

class ThemeVariantNotifier extends Notifier<AppThemeVariant> {
  @override
  AppThemeVariant build() => AppThemeVariant.parse(
    ref.watch(keyValueStoreProvider).getString(StoreKeys.themeVariant),
  );

  Future<void> set(AppThemeVariant variant) async {
    state = variant;
    await ref
        .read(keyValueStoreProvider)
        .setString(StoreKeys.themeVariant, variant.name);
  }
}
