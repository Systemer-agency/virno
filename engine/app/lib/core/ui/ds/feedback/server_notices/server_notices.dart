import 'package:material_ui/material_ui.dart';

import '../../../../models/server_notice.dart';
import '../../dialogs/app_dialog/app_dialog.dart';
import '../../../app_dialog/app_dialog.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_tokens.dart';
import '../../tokens/ds_tone.dart';
import '../notice_banner/notice_banner.dart';

/// The tone of a notice of the server: one with an action needs attention
/// ([StatusTone.warning]); one without an action is informational
/// ([StatusTone.info], `Fix::Informational` of the catalogue).
StatusTone serverNoticeTone(ServerNotice n) =>
    n.how == null ? StatusTone.info : StatusTone.warning;

/// The notices from the server's notice catalogue in a response (`warnings`,
/// `notes`, `problems` of a method, the notices above a report). This is the
/// only way the client shows them: one [NoticeBanner] per notice, with its
/// message and, under it, why (`cause`) and what to do (`fix.how`), unless the
/// message already says so ([ServerNotice.details]). Nothing is shown if there
/// are none. Where banners do not fit (a table cell), [ServerNotice.line] is
/// used.
///
/// [strip] and [dense] are as in [NoticeBanner]. [actions] go on the first
/// banner (they act on the whole block: «Ще N» of the warnings of a document).
/// [onClose] adds «Закрити» (key [closeKey]) to the first banner, which
/// dismisses all of them (the warnings of a save that stay until read).
/// Semantics: a block with a text key is `status:<key>` with the texts of all
/// its banners; the banners have no separate identifiers, so a block inside
/// another `status:` (the result of the setup wizard) keeps its texts there
/// too.
class ServerNotices extends StatelessWidget {
  const ServerNotices(
    this.notices, {
    super.key,
    this.strip = false,
    this.dense = false,
    this.actions = const [],
    this.onClose,
    this.closeKey,
  });

  final List<ServerNotice> notices;
  final bool strip;
  final bool dense;
  final List<Widget> actions;
  final VoidCallback? onClose;
  final Key? closeKey;

  @override
  Widget build(BuildContext context) {
    if (notices.isEmpty) return const SizedBox.shrink();
    final column = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: strip ? 0 : DsSpace.xs,
      children: [
        for (final (i, n) in notices.indexed)
          NoticeBanner(
            tone: serverNoticeTone(n),
            strip: strip,
            dense: dense,
            text: n.message,
            details: n.details,
            actions: i == 0 ? actions : const [],
            onClose: i == 0 ? onClose : null,
            closeKey: i == 0 ? closeKey : null,
          ),
      ],
    );
    return withSemanticsId(keyedId('status', key), column);
  }
}

/// Shows the notices of a command whose outcome the screen reports in one line
/// (a snack bar). The notices need a separate window, or the accountant would
/// not see them. [title] names the command and its object («РК 12:
/// зареєстровано покупцем»). Nothing is shown when [notices] is empty. Key
/// `server-notices-dialog`, semantics `dialog:server-notices`.
Future<void> showServerNoticesDialog(
  BuildContext context, {
  required String title,
  required List<ServerNotice> notices,
}) async {
  if (notices.isEmpty) return;
  await showAppDialog<void>(
    context,
    builder: (context) => AppDialog(
      key: const Key('server-notices-dialog'),
      semanticsId: 'server-notices',
      title: title,
      dismiss: DialogDismiss.close,
      child: ServerNotices(notices, dense: true),
    ),
  );
}
