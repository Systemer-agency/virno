// Drives «Підключити ШІ-агента» (`AgentConnectDialog`): what the agent sees on
// your behalf, «Призначення», «Доступ», the «Читання і запис» warning, the
// limits and «Підключити»; then the token, shown once, with its copy actions
// (the API address, the sections of the agent channels, the prompt), the
// explanations that stand in for a missing action, the examples of questions
// and «Готово».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/users/users_page/agent_connect_dialog/agent_connect_dialog.dart';

import '../../../../harness_core/harness.dart';

class AgentConnectDialogHarness extends AppDialogHarness {
  AgentConnectDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AgentConnectDialogHarness>(
    'діалог «Підключити ШІ-агента»',
    _isDialog,
    AgentConnectDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AgentConnectDialog;

  // ── the form ──────────────────────────────────────────────────────────

  FieldHarness get labelField => field('label');
  DsDropdownHarness get accessField => field('access').dropdown;

  /// «Програма видасть вам токен… Агент діятиме від вашого імені…».
  WidgetHarness get intro =>
      byKey(WidgetHarness.kind, const Key('agent-connect-intro'));

  /// The «Читання і запис» warning.
  NoticeBannerHarness get writeWarning =>
      byKey(NoticeBannerHarness.kind, const Key('agent-connect-write-warning'));

  /// «Перш ніж підключати»: the three limits.
  NoticeBannerHarness get limits =>
      byKey(NoticeBannerHarness.kind, const Key('agent-connect-limits'));

  ButtonHarness get connectButton => button(const Key('agent-connect-save'));

  /// «Що може агент з таким токеном» (a token «Лише читання» only).
  ButtonHarness get readMethodsButton =>
      button(const Key('agent-connect-read-methods'));

  // ── the result ────────────────────────────────────────────────────────

  /// «Токен показано лише зараз…».
  NoticeBannerHarness get onceBanner =>
      byKey(NoticeBannerHarness.kind, const Key('agent-connect-once'));

  /// «Доступ: …. Агент діє від імені «…».».
  WidgetHarness get summary =>
      byKey(WidgetHarness.kind, const Key('agent-connect-summary'));

  /// The token, in full.
  WidgetHarness get token =>
      byKey(WidgetHarness.kind, const Key('agent-connect-token'));

  ButtonHarness get copyTokenButton =>
      button(const Key('agent-connect-copy-token'));
  ButtonHarness get copyPromptButton =>
      button(const Key('agent-connect-copy-prompt'));
  ButtonHarness get copyApiUrlButton =>
      button(const Key('agent-connect-copy-rpc-url'));

  /// The API address.
  WidgetHarness get apiUrl =>
      byKey(WidgetHarness.kind, const Key('agent-connect-rpc-url'));

  /// Why there is no address of the API (the server did not tell).
  NoticeBannerHarness get noSetup =>
      byKey(NoticeBannerHarness.kind, const Key('agent-connect-no-setup'));

  /// Why there is no prompt (a writing token, a failed request).
  WidgetHarness get noPrompt =>
      byKey(WidgetHarness.kind, const Key('agent-connect-no-prompt'));

  ButtonHarness get doneButton => button(const Key('agent-connect-done'));

  /// The labels of the buttons that currently have the focus (none or one).
  List<String> get focusedButtons => [
    for (final b in all(ButtonHarness.kind))
      if (b.hasFocus) b.label,
  ];
}
