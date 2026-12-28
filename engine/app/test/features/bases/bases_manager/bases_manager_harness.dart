// Harness of «Керування базами» on the login screen (`BasesManager`): the
// database list and its commands, the «Адміністратор програми» card, the
// dialogs they open (other sessions). «Створити базу…» opens the steps of
// `FirstRunWizard`. The dialogs of `base_dialogs.dart` (name, confirmation by
// name, the demo template chooser) have their own harness, and the reset dialog
// has that of `BaseResetCard`.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/bases/bases_manager/bases_manager.dart';

import '../../../harness_core/harness.dart';
import '../../settings/base_reset_card/base_reset_card_harness.dart';
import '../first_run_wizard/first_run_wizard_harness.dart';

export '../../settings/base_reset_card/base_reset_card_harness.dart'
    show ResetBaseDialogHarness;
export '../base_dialogs/base_dialogs_harness.dart';
export '../first_run_wizard/first_run_wizard_harness.dart'
    show FirstRunWizardHarness;

class BasesManagerHarness extends Harness {
  BasesManagerHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BasesManagerHarness>(
    'бази екрана входу',
    _isManager,
    BasesManagerHarness.new,
  );

  static bool _isManager(Widget w) => w is BasesManager;

  /// The row of database [id] (`base-row-<id>`).
  WidgetHarness row(String id) =>
      byKey(WidgetHarness.kind, Key('base-row-$id'));

  /// The mark on the database of the login form (`base-current`).
  WidgetHarness currentMark(String id) =>
      row(id).byKey(WidgetHarness.kind, const Key('base-current'));

  /// Clicks the row of [id], which selects it (and focuses the list). A row
  /// also reacts to a double click, so the tap is decided after a delay, and
  /// the clock goes on past it.
  Future<void> select(String id) async {
    await row(id).tap();
    await pump(const Duration(milliseconds: 400));
    await settle();
  }

  /// Taps the row of [id] with a finger: «Увійти» into the database. The first
  /// tap of a finger after the mouse is decided after the delay of a double
  /// click, so the clock goes on past it.
  Future<void> touchRow(String id) async {
    await row(id).touch();
    await pump(const Duration(milliseconds: 400));
    await settle();
  }

  /// Holds the row of [id] with a finger, which selects it for the commands.
  Future<void> holdRow(String id) => row(id).touchAndHold();

  /// The name of database [id] in its row (`base-name-<id>`).
  WidgetHarness nameOf(String id) =>
      row(id).byKey(WidgetHarness.kind, Key('base-name-$id'));

  /// «демо 2025 · відкрито …» of database [id] (`base-description-<id>`).
  WidgetHarness descriptionOf(String id) =>
      row(id).byKey(WidgetHarness.kind, Key('base-description-$id'));

  /// Whether the row of database [id] in the list says [text] (such as «демо,
  /// повний обсяг · …»).
  bool rowSays(String id, String text) => row(id).hasTextContaining(text);

  /// The commands under the list (`ActionButtons` of `bases-commands`).
  ActionFoldHarness get actionLine =>
      byKey(ActionFoldHarness.kind, const Key('bases-commands'));

  /// «⋮» of the commands under the list: «Скинути…» and «Видалити…», which
  /// are red, and on a phone everything but «Увійти».
  ActionMoreButtonHarness get moreCommands =>
      actionLine.first(ActionMoreButtonHarness.kind);

  ButtonHarness get chooseButton => button(const Key('action-choose'));
  ButtonHarness get newButton => button(const Key('action-create'));

  /// «Скопіювати посилання для входу»: only with the login by name.
  ButtonHarness get copyLinkButton => button(const Key('action-copyLink'));

  /// Whether the command [id] of «⋮» can run and, when it cannot, why; the
  /// menu is closed again.
  Future<({bool enabled, String? reason})> command(String id) async {
    final menu = await moreCommands.open();
    final state = (enabled: menu.canRun(id), reason: menu.reasonOf(id));
    await keys.escape();
    return state;
  }

  /// «Назад до входу» (Esc).
  ButtonHarness get backButton => button(const Key('action-back'));

  /// «Адміністратор програми»: what the program keeps, his password, the
  /// journal, the entry and the exit.
  WidgetHarness get serverAdminBar =>
      byKey(WidgetHarness.kind, const Key('server-admin-bar'));
  ButtonHarness get serverJournalButton =>
      button(const Key('action-serverJournal'));

  /// The program administrator's «Змінити пароль…» button.
  ButtonHarness get serverAdminPasswordButton =>
      button(const Key('action-serverAdminPassword'));
  ButtonHarness get serverAdminEnterButton =>
      button(const Key('action-serverAdminEnter'));
  ButtonHarness get serverAdminLeaveButton =>
      button(const Key('action-serverAdminLeave'));

  /// What the server is doing or has done with the selected database after a
  /// program update: its upgrade or re-closing, or the months it left to the
  /// accountant, and why.
  NoticeBannerHarness get upgradeNotice =>
      byKey(NoticeBannerHarness.kind, const Key('base-upgrade-notice'));

  /// The state of the copies outside the server.
  NoticeBannerHarness get offsiteNotice =>
      byKey(NoticeBannerHarness.kind, const Key('offsite-notice'));

  /// «Створити базу…»: the steps of the first start with «Назад».
  Future<FirstRunWizardHarness> newBase() async {
    await newButton.tap();
    return screen.first(FirstRunWizardHarness.kind);
  }

  /// Chooses «Скинути…» for the selected database and returns the reset dialog.
  Future<ResetBaseDialogHarness> reset() async {
    await (await moreCommands.open()).choose('reset');
    return screen.first(ResetBaseDialogHarness.kind);
  }

  /// Chooses «Видалити…» for the selected database.
  Future<void> delete() async =>
      (await moreCommands.open()).choose('markDeletion');
}

/// The database dialogs on the screen.
extension BasesDialogs on Harness {
  /// «У базі працюють інші користувачі» (`other-sessions-dialog`).
  AppDialogHarness get otherSessionsDialog =>
      byKey(AppDialogHarness.kind, const Key('other-sessions-dialog'));

  /// «Завершити їхні сеанси» of [otherSessionsDialog].
  ButtonHarness get endOtherSessionsButton =>
      button(const Key('other-sessions-force'));
}
