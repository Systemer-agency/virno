// Drives «Налаштування → Повідомлення про проблему» (`BugReportTokensView`):
// the two masked token fields, «Перевірити», «Зберегти», «Скинути до
// вбудованих», the status line, the results of a check with their step links
// and the hint «Як створити токен».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/settings_page/bug_report_tokens_view/bug_report_tokens_view.dart';

import '../../../../harness_core/harness.dart';

class BugReportTokensViewHarness extends Harness {
  BugReportTokensViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BugReportTokensViewHarness>(
    'токени звітів про проблему',
    _isView,
    BugReportTokensViewHarness.new,
  );

  static bool _isView(Widget w) => w is BugReportTokensView;

  /// «Токен для повідомлень».
  FieldHarness get issuesField => field('issuesToken');

  /// «Токен для файлів».
  FieldHarness get filesField => field('filesToken');

  /// The field hides what is typed.
  bool isMasked(FieldHarness f) => f
      .first(WidgetHarness.ofType<TextField>())
      .widgetAs<TextField>()
      .obscureText;

  /// «Показати пароль» of a masked field.
  DsFieldButtonHarness revealButton(FieldHarness f) =>
      f.button(isMasked(f) ? 'Показати пароль' : 'Сховати пароль');

  /// The text the tab shows when the build accepts no reports (no token
  /// fields).
  NoticeBannerHarness get reportsOff =>
      byKey(NoticeBannerHarness.kind, const Key('bug-tokens-off'));

  ButtonHarness get checkButton => button(const Key('action-bug-tokens-check'));
  ButtonHarness get saveButton => button(const Key('action-save'));
  ButtonHarness get resetButton => button(const Key('action-bug-tokens-reset'));

  /// «Повідомлення створюються від імені …» / «Використовуються вбудовані …».
  NoticeBannerHarness get status =>
      byKey(NoticeBannerHarness.kind, const Key('bug-tokens-status'));

  /// The check result for `issues` / `files`.
  NoticeBannerHarness check(String kind) =>
      byKey(NoticeBannerHarness.kind, Key('bug-tokens-check-$kind'));

  /// «Показати крок N підказки» of a failed check.
  ButtonHarness stepLink(int step) => button(Key('bug-tokens-step-$step'));

  /// «Змінюється лише на комп'ютері, де запущено програму».
  WidgetHarness get readOnlyNotice =>
      byKey(WidgetHarness.kind, const Key('bug-tokens-readonly'));

  /// The card «Як створити токен».
  WidgetHarness get howto =>
      byKey(WidgetHarness.kind, const Key('bug-tokens-howto'));

  /// The card header: the focus stop that opens the card (Enter / Space).
  WidgetHarness get howtoHeader =>
      howto.first(WidgetHarness.ofType<ListTile>());

  /// Step [n] of the hint (shown only when the card is open).
  WidgetHarness howtoStep(int n) =>
      byKey(WidgetHarness.kind, Key('bug-tokens-howto-step-$n'));

  /// Whether the step is highlighted: the one a link of a failed check points
  /// at.
  bool isHighlighted(int n) =>
      howtoStep(n).widgetAs<Container>().decoration is BoxDecoration &&
      (howtoStep(n).widgetAs<Container>().decoration! as BoxDecoration).color !=
          null;

  /// «Ця сама інструкція в «Можливостях програми»».
  ButtonHarness get helpLink => button(const Key('bug-tokens-help'));

  /// The confirmation question of «Скинути до вбудованих».
  ConfirmDialogHarness get resetQuestion =>
      screen.first(ConfirmDialogHarness.kind);
}
