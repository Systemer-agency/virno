// Harness of the server address card of the settings
// (`ServerSettingsCard`): the address, «Застосувати» and the state of the
// connection.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/server_settings_card/server_settings_card.dart';

import '../../harness_core/harness.dart';

class ServerSettingsCardHarness extends Harness {
  ServerSettingsCardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ServerSettingsCardHarness>(
    'сервер',
    _isCard,
    ServerSettingsCardHarness.new,
  );

  static bool _isCard(Widget w) => w is ServerSettingsCard;

  /// The server address (`server-url`).
  TextFieldHarness get url =>
      byKey(TextFieldHarness.kind, const Key('server-url'));

  /// «Застосувати» (`server-url-apply`).
  ButtonHarness get applyButton => button(const Key('server-url-apply'));

  /// «Типова» / «Локальний» (`server-url-reset`).
  ButtonHarness get resetButton => button(const Key('server-url-reset'));

  /// «Скопіювати адресу» (`server-url-copy`).
  ButtonHarness get copyButton => button(const Key('server-url-copy'));

  /// «Пароль адміністратора програми»: whether it is set and where from.
  WidgetHarness get adminPassword =>
      byKey(WidgetHarness.kind, const Key('server-admin-password'));

  /// «Змінити пароль…» / «Задати пароль…» for the server administrator.
  ButtonHarness get adminPasswordButton =>
      button(const Key('server-admin-password-change'));

  /// Types [address] and applies it.
  Future<void> apply(String address) async {
    await url.enterText(address);
    await applyButton.tap();
  }
}

/// The card on any harness (the settings page shows it).
extension ServerSettingsLookup on Harness {
  ServerSettingsCardHarness get serverSettings =>
      screen.first(ServerSettingsCardHarness.kind);

  /// The server address of the settings (`server-url`).
  TextFieldHarness get serverUrl => serverSettings.url;

  /// «Застосувати» of the server address.
  ButtonHarness get serverUrlApply => serverSettings.applyButton;
}
