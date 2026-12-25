import 'package:material_ui/material_ui.dart';

import '../../../core/config/server_config.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/server_settings_card/server_settings_card.dart';
import '../base_reset_card/base_reset_card.dart';
import 'bug_report_tokens_view/bug_report_tokens_view.dart';
import 'exchange_rates_view.dart';
import 'interface_settings_view.dart';
import 'network_settings_view.dart';
import 'period_policy_view.dart';
import 'norms_view/norms_view.dart';
import 'program_settings_view/program_settings_view.dart';
import 'reference_data_view/reference_data_view.dart';
import '../../../core/models/server_enums.g.dart';

// The «Налаштування» tabs come from the generated enums.
export '../../../core/models/server_enums.g.dart' show SettingsTab;

/// The titles of the «Налаштування» tabs ([SettingsTab], `/settings?tab=…`).
extension SettingsTabLabel on SettingsTab {
  String get label => switch (this) {
    SettingsTab.general => 'База даних',
    SettingsTab.accounting => 'Період і облікова політика',
    SettingsTab.norms => 'Норми законодавства',
    // Short, so that the eight tabs fit 1280 px without «Усі вкладки»; the
    // screen and the menu item keep «Налаштування програми».
    SettingsTab.program => 'Програма',
    SettingsTab.rates => 'Курси валют',
    SettingsTab.interface => 'Інтерфейс',
    SettingsTab.network => 'Мережевий доступ',
    SettingsTab.bugReports => 'Повідомлення про проблему',
    SettingsTab.referenceData => 'Довідкові дані',
  };
}

/// The tab of `?tab=` of `/settings`, by the Dart name of the value
/// (`norms`, `bugReports`); anything else is [SettingsTab.general].
SettingsTab settingsTabOf(String? name) =>
    SettingsTab.values.where((t) => t.name == name).firstOrNull ??
    SettingsTab.general;

/// «Налаштування»: the open database and its reset, the period lock date, the
/// accounting policy, the norms of the legislation with their effective dates,
/// the program settings, exchange rates, interface options, network access and
/// the user's own bug report tokens. The server address is a developer setting:
/// in the embedded client (app mode) it is folded under «Для розробника».
class SettingsPage extends StatelessWidget {
  const SettingsPage({
    super.key,
    this.initialTab = SettingsTab.general,
    this.currency,
    this.normArea,
    this.option,
    this.module,
    this.setting,
  });

  final SettingsTab initialTab;

  /// The currency «Курси валют» opens on (`&currency=EUR`); `null` means the
  /// first foreign one.
  final String? currency;

  /// The area the list of the norms is filtered by (`&area=PAYROLL`).
  final String? normArea;

  /// The «Облікова політика» option that gets focus
  /// (`&option=payroll.retroDepth`); `null` means the first field.
  final String? option;

  /// The module «Налаштування програми» opens filtered by (`&module=cash`, a
  /// section item); `null` means every module.
  final String? module;

  /// The setting «Налаштування програми» open on
  /// (`&setting=cash.advance_report_window_days`, the card of an
  /// explanation).
  final String? setting;

  @override
  Widget build(BuildContext context) {
    return AppTabController(
      length: SettingsTab.values.length,
      initialIndex: initialTab.index,
      child: PageFrame(
        title: 'Налаштування',
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            AppTabBar.page(
              tabs: [
                for (final t in SettingsTab.values)
                  AppTab(t.label, key: Key('settings-tab-${t.name}')),
              ],
            ),
            Expanded(
              child: AppTabView(
                children: [
                  ListView(
                    padding: DsPage.body,
                    children: const [
                      BaseResetCard(),
                      SizedBox(height: 16),
                      ServerConfig.embedded
                          ? _DeveloperSection(child: ServerSettingsCard())
                          : ServerSettingsCard(),
                    ],
                  ),
                  PeriodPolicyView(option: option),
                  NormsView(area: normArea),
                  ProgramSettingsView(module: module, setting: setting),
                  ExchangeRatesView(currency: currency),
                  const InterfaceSettingsView(),
                  const NetworkSettingsView(),
                  const BugReportTokensView(),
                  const ReferenceDataView(),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// «Для розробника»: folded by default in the embedded client.
class _DeveloperSection extends StatelessWidget {
  const _DeveloperSection({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => ExpansionTile(
    key: const Key('developer-section'),
    tilePadding: EdgeInsets.zero,
    title: const Text('Для розробника'),
    subtitle: const Text('Адреса сервера обліку'),
    children: [child],
  );
}
