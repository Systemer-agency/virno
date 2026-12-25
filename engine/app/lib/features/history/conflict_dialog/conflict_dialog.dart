import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/ds/ds.dart';
import '../compare_dialog/compare_dialog.dart';
import '../history_models.dart';

/// What the user chose in [ConflictDialog].
enum ConflictChoice {
  /// «Оновити (мої зміни буде втрачено)».
  reload,

  /// «Повернутися до форми»: the changes stay, the user carries them over.
  back,
}

/// Shown for a 1005 while saving: the server's message names who changed the
/// object and when. «Порівняти» shows what they changed and what this form
/// changed, «Оновити» loads their version, «Повернутися до форми» (Esc) keeps
/// the unsaved changes. Pops a [ConflictChoice] (`null` means back).
class ConflictDialog extends StatelessWidget {
  const ConflictDialog({
    super.key,
    required this.info,
    required this.objectTitle,
    this.theirs,
    this.mine,
    this.catalog = false,
  });

  final ConflictInfo info;

  /// «Реалізація товарів і послуг РН-000012» for the compare dialog.
  final String objectTitle;

  /// The other user's changes: `diff {from: yourVersion, to: currentVersion}`;
  /// `null` if they cannot be compared (an older server).
  final Future<DiffResult> Function()? theirs;

  /// The unsaved changes of the form: `diff {from: yourVersion, doc: form}`.
  final Future<DiffResult> Function()? mine;

  /// A catalog item rather than a document (the title).
  final bool catalog;

  void _compare(BuildContext context) {
    final who = info.authorShort;
    unawaited(
      showAppDialog<void>(
        context,
        builder: (_) => VersionCompareDialog(
          title: 'Порівняння: $objectTitle',
          tabs: [
            if (theirs case final load?)
              CompareTab(
                key: const Key('conflict-theirs'),
                label: 'Що змінив(-ла) $who',
                load: load,
              ),
            if (mine case final load?)
              CompareTab(
                key: const Key('conflict-mine'),
                label: 'Мої незаписані зміни',
                load: load,
              ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final canCompare = info.comparable && (theirs != null || mine != null);
    return AppDialog(
      key: const Key('conflict-dialog'),
      title: catalog
          ? 'Елемент змінив інший користувач'
          : 'Документ змінив інший користувач',
      icon: DsIcons.syncProblem,
      iconTone: StatusTone.warning,
      dismissLabel: AppCommands.withKey(
        context,
        'Повернутися до форми',
        const SingleActivator(LogicalKeyboardKey.escape),
      ),
      dismissKey: const Key('conflict-back'),
      dismissResult: ConflictChoice.back,
      dismissAutofocus: true,
      actions: [
        if (canCompare)
          OutlinedButton(
            key: const Key('conflict-compare'),
            onPressed: () => _compare(context),
            child: const Text('Порівняти'),
          ),
      ],
      primary: DialogPrimary.button(
        key: const Key('conflict-reload'),
        onPressed: () => Navigator.of(context).pop(ConflictChoice.reload),
        label: const Text('Оновити (мої зміни буде втрачено)'),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(info.message, key: const Key('conflict-message')),
          const SizedBox(height: DsDialog.gap),
          Text(
            'Автоматичного злиття немає: порівняйте версії й перенесіть '
            'свої зміни після оновлення.',
            style: DsText.caption(context),
          ),
        ],
      ),
    );
  }
}
