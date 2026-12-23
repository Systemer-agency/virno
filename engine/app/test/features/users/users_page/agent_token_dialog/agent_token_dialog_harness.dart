// Drives «Видати токен агента» (`AgentTokenDialog`): «Призначення», «Доступ»,
// what the agent sees on your behalf, «Видати»; then the token, shown once,
// with «Скопіювати токен», the API address (or why there is none), the sections
// of the agent channels and «Готово».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/users/users_page/agent_token_dialog/agent_token_dialog.dart';

import '../../../../harness_core/harness.dart';

class AgentTokenDialogHarness extends AppDialogHarness {
  AgentTokenDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AgentTokenDialogHarness>(
    'діалог токена агента',
    _isDialog,
    AgentTokenDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AgentTokenDialog;

  FieldHarness get labelField => field('label');
  DsDropdownHarness get accessField => field('access').dropdown;

  /// «Агент діятиме від вашого імені й бачитиме все, що бачите ви…».
  WidgetHarness get onBehalfNote =>
      byKey(WidgetHarness.kind, const Key('agent-token-on-behalf'));

  ButtonHarness get issueButton => button(const Key('agent-token-save'));

  /// The token once issued.
  DsReadOnlyFieldHarness get tokenField =>
      byKey(DsReadOnlyFieldHarness.kind, const Key('agent-token-value'));

  /// «Токен показано лише зараз…».
  NoticeBannerHarness get onceBanner =>
      byKey(NoticeBannerHarness.kind, const Key('agent-token-once'));

  ButtonHarness get copyButton => button(const Key('agent-token-copy'));

  /// The API address.
  DsReadOnlyFieldHarness get apiUrlField =>
      byKey(DsReadOnlyFieldHarness.kind, const Key('agent-token-rpc-url'));
  ButtonHarness get copyApiUrlButton =>
      button(const Key('agent-token-copy-rpc-url'));

  /// Why there is no address of the API (the server did not tell).
  NoticeBannerHarness get noSetup =>
      byKey(NoticeBannerHarness.kind, const Key('agent-token-no-setup'));

  ButtonHarness get doneButton => button(const Key('agent-token-done'));
}
