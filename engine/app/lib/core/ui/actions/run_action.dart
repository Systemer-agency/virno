import 'package:material_ui/material_ui.dart';

import '../../diagnostics/ui_events.dart';
import '../ds/ds.dart';
import '../error_view/error_view.dart';
import 'app_action.dart';

/// Ids of the running actions, per context they were started from (a button
/// keeps its element across rebuilds, and an `ActionHost` keeps its own).
final _running = Expando<Set<String>>('running actions');

/// The pipeline of one action: unavailable → nothing; with a question
/// (`confirm`) → [showConfirmDialog] («<label>?», the question, a confirm
/// button named after the action; a `destructive` action without `confirm` asks
/// in its own `run`); declined → nothing; then [AppAction.run]: a returned text
/// → [showSnack], an exception → [showErrorSnack]. A second call for the same
/// action from the same place while the first one is running is ignored.
Future<void> runAction(BuildContext context, AppAction action) async {
  if (!action.enabled) return;
  final running = _running[context] ??= <String>{};
  if (!running.add(action.id)) return;
  // Records the UI event: which command ran and how it was triggered.
  UiEvents.instance.command(action.id);
  try {
    final confirm = action.confirm;
    if (confirm != null) {
      final ok = await showConfirmDialog(
        context,
        title: '${action.label}?',
        message: confirm,
        confirmLabel: action.label,
        destructive: action.destructive,
      );
      if (!ok || !context.mounted) return;
    }
    final String? message;
    try {
      message = await action.run();
    } on Object catch (e) {
      if (context.mounted) showErrorSnack(context, e);
      return;
    }
    if (message != null && context.mounted) showSnack(context, message);
  } finally {
    running.remove(action.id);
  }
}
