import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/models.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/ds/ds.dart';
import '../../history/catalog_history_dialog/catalog_history_dialog.dart';
import '../../history/conflict_dialog/conflict_dialog.dart';
import '../../history/history_api.dart';
import '../../print/print_intent.dart';

/// Ids of the card's own actions, which have no server command behind them:
/// «Записати і закрити» is the client closing after the server's «Записати»;
/// the print forms come from `print.form.list` (the types publish no `PRINT`);
/// the history is a client dialog.
abstract final class CatalogItemActionIds {
  static const saveAndClose = 'saveAndClose';
  static const print = 'print';

  /// Ctrl+Alt+P (web): «Зберегти PDF» of the default form, a key only.
  static const printSave = 'print-save';
  static const history = 'history';
}

/// Ctrl+H: the item's history.
const historyShortcut = SingleActivator(LogicalKeyboardKey.keyH, control: true);

/// The type's [standard] command, or, if the metadata has none (an older
/// server), the same command as the engine describes it.
CommandMeta _command(CatalogTypeMeta meta, StandardCommand standard) =>
    meta.action(standard.id) ??
    switch (standard) {
      StandardCommand.markDeletion => const CommandMeta(
        id: 'markDeletion',
        label: 'Позначити на вилучення',
        method: 'catalog.markDeleted',
        destructive: true,
        confirm: 'Позначити елемент на вилучення?',
        standard: StandardCommand.markDeletion,
      ),
      StandardCommand.create ||
      StandardCommand.copy ||
      StandardCommand.edit ||
      StandardCommand.post ||
      StandardCommand.unpost ||
      StandardCommand.print => const CommandMeta(
        id: 'edit',
        label: 'Записати',
        method: 'catalog.save',
        standard: StandardCommand.edit,
      ),
    };

/// The actions of a catalog item card, in button order («Що береться з
/// моделі»): the model's `EDIT` «Записати» (Ctrl+S) and «Записати і закрити»
/// over the same save (Ctrl+Enter), shown as one button «Записати і закрити ▾»
/// with «Записати» in its menu (`AppAction.menu`). The page also has, for a
/// saved item, the model's `MARK_DELETION` (no key; «Зняти позначку» for a
/// marked item) and the card commands a module provides (the type's `actions`
/// without a `standard`, such as «Створити бак» on the vehicle card, run by
/// [runCommand]), plus the type's [extra] actions. Print (Ctrl+P; on the web
/// also «Зберегти PDF», Ctrl+Alt+P) and the history (Ctrl+H) have their own
/// buttons and are listed for their keys. A card opened from a field
/// ([fromField]) only saves: no deletion mark there.
List<AppAction> catalogItemActions({
  required CatalogTypeMeta meta,
  required CatalogItem? item,
  required bool fromField,
  required bool printable,
  required Future<String?> Function() save,
  required Future<String?> Function() saveAndClose,
  required Future<String?> Function() toggleDeletion,
  required Future<String?> Function() history,
  required Future<String?> Function() print,
  required Future<String?> Function(CommandMeta command) runCommand,
  List<AppAction> extra = const [],
}) {
  if (item == null) return const [];
  final available = item.availableActions;
  final saved = !item.isNew;
  final edit = _command(meta, StandardCommand.edit);
  final mark = _command(meta, StandardCommand.markDeletion);
  return [
    if (printable)
      AppAction(
        id: CatalogItemActionIds.print,
        label: 'Друк',
        shortcut: AppCommands.print,
        // Without the right to print: on its place, with the reason.
        enabled: available.isEnabled(StandardCommand.print.id),
        disabledReason: available.reasonOf(StandardCommand.print.id),
        run: print,
      ),
    if (printable && offerPdfSave)
      AppAction(
        id: CatalogItemActionIds.printSave,
        label: 'Зберегти PDF',
        shortcut: AppCommands.savePdf,
        enabled: available.isEnabled(StandardCommand.print.id),
        disabledReason: available.reasonOf(StandardCommand.print.id),
        run: () => PrintIntent.saving(print),
      ),
    if (saved)
      AppAction(
        id: CatalogItemActionIds.history,
        label: 'Історія змін',
        shortcut: historyShortcut,
        run: history,
      ),
    if (saved && !fromField)
      if (item.deletionMark)
        AppAction(
          id: mark.id,
          label: 'Зняти позначку',
          icon: DsIcons.restore,
          enabled: available.isEnabled(mark.id),
          disabledReason: available.reasonOf(mark.id),
          confirm: '«${item.display}»: зняти позначку на вилучення?',
          run: toggleDeletion,
        )
      else
        AppAction(
          id: mark.id,
          label: mark.label,
          icon: DsIcons.delete,
          enabled: available.isEnabled(mark.id),
          disabledReason: available.reasonOf(mark.id),
          destructive: mark.destructive,
          confirm: '«${item.display}»: ${mark.confirm ?? '${mark.label}?'}',
          run: toggleDeletion,
        ),
    if (saved && !fromField)
      for (final c in meta.actions)
        if (c.standard == null && c.scope == CommandScope.item)
          AppAction.fromCommand(
            c,
            available: available,
            run: () => runCommand(c),
          ),
    if (!fromField) ...extra,
    AppAction.fromCommand(
      edit,
      available: available,
      shortcut: AppCommands.save,
      run: save,
    ),
    AppAction(
      id: CatalogItemActionIds.saveAndClose,
      label: 'Записати і закрити',
      shortcut: AppCommands.submit,
      primary: true,
      // «Записати і закрити ▾» with «Записати» in its menu
      menu: [edit.id],
      enabled: available.isEnabled(edit.id),
      disabledReason: available.reasonOf(edit.id),
      run: saveAndClose,
    ),
  ];
}

/// «Історія змін» of a saved item: `true` when a version was restored (the
/// card reads the item again).
Future<bool> showCatalogHistory(
  BuildContext context, {
  required CatalogTypeMeta meta,
  required CatalogItem item,
  required bool dirty,
}) async {
  final restored = await showAppDialog<CatalogItem>(
    context,
    builder: (_) => CatalogHistoryDialog(
      type: meta.code,
      id: item.id!,
      title: '${meta.label}: ${item.display}',
      currentVersion: item.version,
      dirty: dirty,
    ),
  );
  return restored != null;
}

/// Handles 1005 for catalogs: «Порівняти» asks `catalog.version.diff` for the
/// other user's changes and the card's own. Returns `true` on «Оновити»: the
/// card reads the saved item.
Future<bool> resolveCatalogConflict(
  BuildContext context,
  WidgetRef ref, {
  required CatalogTypeMeta meta,
  required ConflictInfo info,
  required CatalogItem form,
}) async {
  final id = form.id;
  if (id == null) return false;
  final api = ref.read(historyApiProvider);
  final yours = info.yourVersion ?? form.version;
  final choice = await showAppDialog<ConflictChoice>(
    context,
    builder: (_) => ConflictDialog(
      info: info,
      catalog: true,
      objectTitle: '${meta.label}: ${form.display}',
      theirs: info.comparable
          ? () => api.catalogDiff(id, from: yours, to: info.currentVersion)
          : null,
      mine: info.comparable
          ? () => api.catalogDiff(id, from: yours, item: form.toJson())
          : null,
    ),
  );
  return choice == ConflictChoice.reload;
}
