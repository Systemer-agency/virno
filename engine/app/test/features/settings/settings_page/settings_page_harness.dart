// Drives «Налаштування» (`SettingsPage`): the tabs, the card of the open
// database with its reset dialog, and the interface switches.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/settings/settings_page/interface_settings_view.dart';
import 'package:oblik/features/settings/settings_page/settings_page.dart';

import '../../../harness_core/harness.dart';
import '../../../core/ui/theme_picker/theme_picker_harness.dart';
import '../base_reset_card/base_reset_card_harness.dart';

export '../base_reset_card/base_reset_card_harness.dart';

class SettingsPageHarness extends Harness {
  SettingsPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SettingsPageHarness>(
    'налаштування',
    _isPage,
    SettingsPageHarness.new,
  );

  static bool _isPage(Widget w) => w is SettingsPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// The tab strip (`settings-tab-<name>`).
  AppTabBarHarness get tabs => first(AppTabBarHarness.kind);

  /// «Сервер обліку» with the address of the server (`server-url`).
  WidgetHarness get serverUrl =>
      byKey(WidgetHarness.kind, const Key('server-url'));

  BaseResetCardHarness get baseCard => first(BaseResetCardHarness.kind);
}

/// `InterfaceSettingsView`: the switches of the interface (`pref-…`).
class InterfaceSettingsViewHarness extends Harness {
  InterfaceSettingsViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<InterfaceSettingsViewHarness>(
    'налаштування інтерфейсу',
    _isView,
    InterfaceSettingsViewHarness.new,
  );

  static bool _isView(Widget w) => w is InterfaceSettingsView;

  /// The switch `pref-<name>` (`show-all-sections`, `show-tech-codes`).
  WidgetHarness pref(String name) =>
      byKey(WidgetHarness.kind, Key('pref-$name'));

  /// «Щільність таблиць»: «Звичайна» and «Щільна».
  AppSegmentedHarness get density =>
      byKey(AppSegmentedHarness.kind, const Key('pref-density'));

  /// The sizes of a grid row in the theme the application is drawn in.
  DsGridSize get gridSize => DsGridSize.of(element);

  /// «Тема оформлення»: the cards of the themes.
  ThemePickerHarness get theme =>
      byKey(ThemePickerHarness.kind, const Key('pref-theme'));

  /// The chosen theme's description under the switch.
  String get themeDescription =>
      byKey(WidgetHarness.kind, const Key('pref-theme-description')).text;

  /// The accent colour of the theme the application is currently drawn in.
  Color get accent => Theme.of(element).colorScheme.primary;

  /// The fill of the navigation panel in the current theme.
  Color get navBackground => DsColors.of(element).navBackground;
}
