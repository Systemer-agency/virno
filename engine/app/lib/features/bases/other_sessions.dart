import 'package:material_ui/material_ui.dart';

import '../../core/rpc/rpc_exception.dart';
import '../../core/ui/ds/ds.dart';

/// 1006 `{kind: "OTHER_SESSIONS", sessions: [...]}` of `infobase.reset` /
/// `restore` / `delete` and `server.shutdown` without `force`.
bool isOtherSessionsError(Object? e) =>
    e is RpcException &&
    e.code == RpcErrorCode.businessRule &&
    e.kind == 'OTHER_SESSIONS';

/// Runs [run] without `force`; if others are working in the database, shows
/// their names, and on «Завершити їхні сеанси» runs it again with `force`.
/// Returns `null` if the user cancels.
Future<T?> runEndingOtherSessions<T>(
  BuildContext context,
  Future<T> Function(bool force) run,
) async {
  try {
    return await run(false);
  } on RpcException catch (e) {
    if (!isOtherSessionsError(e) || !context.mounted) rethrow;
    // Ending other people's sessions loses their unsaved forms: a
    // destructive confirmation («Скасувати» has the focus).
    final ok = await showConfirmDialog(
      context,
      key: const Key('other-sessions-dialog'),
      title: 'У базі працюють інші користувачі',
      message: e.message,
      confirmLabel: 'Завершити їхні сеанси',
      confirmKey: const Key('other-sessions-force'),
      destructive: true,
    );
    if (!ok) return null;
    return run(true);
  }
}
