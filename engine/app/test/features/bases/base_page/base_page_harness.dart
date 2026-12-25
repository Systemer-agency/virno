// Harness of «Адміністрування → Ця база» (`BasePage`): the open database, its
// commands, the backups dialog it opens and the reset card under it
// (`BaseResetCard`, which has its own harness). The dialogs of
// `base_dialogs.dart` (name, confirmation by name) have their own harness.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/bases/base_page/base_page.dart';

import '../../../harness_core/harness.dart';
import '../../settings/base_reset_card/base_reset_card_harness.dart';
import '../base_dialogs/base_dialogs_harness.dart';

export '../../settings/base_reset_card/base_reset_card_harness.dart';
export '../base_dialogs/base_dialogs_harness.dart';

class BasePageHarness extends Harness {
  BasePageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<BasePageHarness>(
    'ця база',
    _isPage,
    BasePageHarness.new,
  );

  static bool _isPage(Widget w) => w is BasePage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  /// «Відкрита база»: the name, what it is and the commands.
  WidgetHarness get card => byKey(WidgetHarness.kind, const Key('base-card'));

  /// The name of the open database.
  String get name =>
      byKey(WidgetHarness.kind, const Key('base-card-name')).text;

  /// «демо 2025 · відкрито …» of the open database.
  String get baseDescription =>
      byKey(WidgetHarness.kind, const Key('base-card-description')).text;

  /// «Одна база» of `ledgerd serve --db` (no registry).
  WidgetHarness get developmentMode =>
      byKey(WidgetHarness.kind, const Key('base-development-mode'));

  /// The row of commands (`ActionFold` of `base-commands`).
  ActionFoldHarness get actionLine =>
      byKey(ActionFoldHarness.kind, const Key('base-commands'));

  ButtonHarness get renameButton => button(const Key('action-rename'));
  ButtonHarness get copyButton => button(const Key('action-copy'));
  ButtonHarness get backupsButton => button(const Key('action-backups'));
  ButtonHarness get revealButton => button(const Key('action-reveal'));

  /// «Дозаповнити демо-дані» (for a database whose seeding was interrupted).
  ButtonHarness get resumeSeedingButton =>
      button(const Key('action-demoExtend'));

  /// «Вийти й обрати іншу базу».
  ButtonHarness get leaveButton => button(const Key('action-leave'));

  /// What the server did with the open database after a program update: the
  /// months it left to the accountant, and why.
  NoticeBannerHarness get upgradeNotice =>
      byKey(NoticeBannerHarness.kind, const Key('base-upgrade-notice'));

  /// The reset card under the commands.
  BaseResetCardHarness get resetCard => first(BaseResetCardHarness.kind);

  /// «Резервні копії…».
  Future<BackupsDialogHarness> backups() async {
    await backupsButton.tap();
    return screen.backupsDialog;
  }
}

/// «Резервні копії»: the copies, «Створити копію», «Відновити…».
class BackupsDialogHarness extends AppDialogHarness {
  BackupsDialogHarness(super.tester, super.root, super.description);

  /// Whether the copies of the database reach the storage outside the server.
  NoticeBannerHarness get offsiteNotice =>
      byKey(NoticeBannerHarness.kind, const Key('base-offsite-notice'));

  ButtonHarness get backupNowButton =>
      first(ActionButtonsHarness.kind).action('backupNow');

  Future<void> backupNow() => backupNowButton.tap();

  static const _copy = HarnessKind<WidgetHarness>(
    'копія',
    _isCopy,
    WidgetHarness.new,
  );

  static bool _isCopy(Widget w) => w is ListTile;

  /// «Відновити…» of the copy [file] (the row has no key: found by its
  /// file name).
  Future<ConfirmByNameDialogHarness> restore(String file) async {
    await where(
      _copy,
      (r) => r.texts.contains(file),
      what: '«$file»',
    ).first(ButtonHarness.kind).tap();
    return screen.confirmByNameDialog;
  }
}

/// The backups dialog on the screen.
extension BackupsDialogLookup on Harness {
  BackupsDialogHarness get backupsDialog => byKey(
    const HarnessKind<BackupsDialogHarness>(
      'резервні копії',
      _isAppDialog,
      BackupsDialogHarness.new,
    ),
    const Key('backups-dialog'),
  );
}

bool _isAppDialog(Widget w) => w is AppDialog;
