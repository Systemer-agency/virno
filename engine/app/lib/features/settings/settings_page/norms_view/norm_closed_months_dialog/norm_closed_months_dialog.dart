import 'package:material_ui/material_ui.dart';

import '../../../../../core/ui/app_dialog/app_dialog.dart';
import '../../../../../core/ui/ds/ds.dart';
import '../../../settings_api.dart';

/// The confirmation before a change of a norm's versions: what is being done
/// ([what]) and, if the server's trial write ([trial]) named them, the closed
/// months it touches, by organization: which will need re-closing and which
/// become closed again (the server's warning). The list comes from the server,
/// never from the client.
///
/// Changing closed months is a dangerous action: «Скасувати» has focus, Enter
/// declines, and the red button is reached with Tab. Without the right to
/// change closed months (`mayTouchClosed: false`) the button stays disabled and
/// the server's reason is shown under the months. Pops `true` when confirmed.
class NormClosedMonthsDialog extends StatelessWidget {
  const NormClosedMonthsDialog({
    super.key,
    required this.title,
    required this.what,
    required this.trial,
    required this.confirmLabel,
    this.destructive = false,
  });

  final String title;
  final String what;
  final NormWriteResult trial;
  final String confirmLabel;

  /// Whether this is a withdrawal, which is dangerous even without closed
  /// months: «Скасувати» has focus.
  final bool destructive;

  /// Whether confirmation is possible: nothing closed is touched, or the caller
  /// may touch it.
  bool get allowed => !trial.touchesClosed || trial.mayTouchClosed;

  @override
  Widget build(BuildContext context) {
    final touches = trial.touchesClosed;
    final danger = touches || destructive;
    return AppDialog(
      key: const Key('norm-closed-months-dialog'),
      semanticsId: 'norm-closed-months',
      title: title,
      icon: touches ? Icons.warning_amber_rounded : null,
      iconTone: StatusTone.warning,
      dismissResult: false,
      dismissAutofocus: danger || !allowed,
      primary: danger
          ? DialogPrimary.dangerous(
              key: const Key('norm-closed-months-ok'),
              onPressed: allowed ? () => Navigator.of(context).pop(true) : null,
              label: Text(confirmLabel),
            )
          : DialogPrimary.button(
              key: const Key('norm-closed-months-ok'),
              autofocus: true,
              onPressed: () => Navigator.of(context).pop(true),
              label: Text(confirmLabel),
            ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(what, key: const Key('norm-closed-months-what')),
          if (trial.notices.isNotEmpty) ...[
            const SizedBox(height: DsSpace.md),
            ServerNotices(
              key: const Key('norm-closed-months-notices'),
              trial.notices,
              dense: true,
            ),
          ],
          if (!allowed) ...[
            const SizedBox(height: DsSpace.md),
            NoticeBanner(
              key: const Key('norm-closed-months-refusal'),
              tone: StatusTone.error,
              text:
                  trial.reason ??
                  'Записати зміну закритих місяців може лише той, кому '
                      'надано право «Версія норми в закритому періоді»',
              dense: true,
            ),
          ],
        ],
      ),
    );
  }
}

/// A change to the accountant's layer with its trial write. The trial runs
/// first; a change that touches no closed month is written at once, unless
/// [ask] is set (a withdrawal is always confirmed, and [destructive] puts focus
/// on «Скасувати»). Otherwise [NormClosedMonthsDialog] shows the months the
/// server named, and the write goes with their confirmation. [call] runs the
/// method with `trial` / `confirmClosedMonths`; [asking] is told when the
/// question opens and closes (so a busy button does not spin under it). Returns
/// the response of the write, or `null` if the accountant did not confirm.
/// Server errors go to the caller.
Future<NormWriteResult?> writeNormChange(
  BuildContext context, {
  required String title,
  required String what,
  required String confirmLabel,
  required Future<NormWriteResult> Function({
    required bool trial,
    required bool confirm,
  })
  call,
  bool ask = false,
  bool destructive = false,
  ValueChanged<bool>? asking,
}) async {
  final trial = await call(trial: true, confirm: false);
  if (!trial.touchesClosed && !ask) {
    return call(trial: false, confirm: false);
  }
  if (!context.mounted) return null;
  asking?.call(true);
  final ok = await showAppDialog<bool>(
    context,
    builder: (_) => NormClosedMonthsDialog(
      title: title,
      what: what,
      trial: trial,
      confirmLabel: confirmLabel,
      destructive: destructive,
    ),
  );
  asking?.call(false);
  if (ok != true) return null;
  return call(trial: false, confirm: trial.touchesClosed);
}
