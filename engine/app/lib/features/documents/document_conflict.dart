import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/ui/app_dialog/app_dialog.dart';
import '../history/conflict_dialog/conflict_dialog.dart';
import '../history/history_api.dart';
import 'document_editor.dart';

/// After a failed save, a 1005 of [e] opens [ConflictDialog]: «Порівняти» calls
/// `doc.version.diff` twice (the other user's changes and the form's changes),
/// «Оновити» reloads the form, and «Повернутися до форми» keeps it as it is.
/// Other errors are left to the form's banner.
Future<void> showDocumentConflict(
  BuildContext context,
  WidgetRef ref,
  DocumentEditor e,
) async {
  final info = ConflictInfo.fromRpc(e.actionError);
  final doc = e.doc;
  if (info == null || doc == null || doc.id == null) return;
  final api = ref.read(historyApiProvider);
  final id = doc.id!;
  final form = doc.toJson();
  final yours = info.yourVersion ?? doc.version;
  final title = '${e.meta.label} ${doc.number ?? ''} від ${Fmt.date(doc.date)}'
      .trim();
  final choice = await showAppDialog<ConflictChoice>(
    context,
    builder: (_) => ConflictDialog(
      info: info,
      objectTitle: title,
      theirs: info.comparable
          ? () => api.docDiff(id, from: yours, to: info.currentVersion)
          : null,
      mine: info.comparable
          ? () => api.docDiff(id, from: yours, doc: form)
          : null,
    ),
  );
  if (choice == ConflictChoice.reload) await e.reload();
}

/// «Цей документ змінено: Анна Коваль, 10:42.» of the stale strip;
/// `null` without an author.
String? staleAuthorText(DocumentEditor e) {
  final by = e.staleBy;
  if (by == null || by.name.isEmpty) return null;
  final at = e.staleAt;
  String two(int n) => n.toString().padLeft(2, '0');
  final time = at == null ? '' : ', ${two(at.hour)}:${two(at.minute)}';
  return 'Цей документ змінено: ${by.name}$time.';
}

/// «Порівняти» of the stale strip: the server's version against the form.
Future<void> compareStaleDocument(
  BuildContext context,
  WidgetRef ref,
  DocumentEditor e,
) async {
  final doc = e.doc;
  if (doc == null || doc.id == null) return;
  final info = ConflictInfo(
    message: staleAuthorText(e) ?? 'Документ змінено на сервері.',
    id: doc.id,
    yourVersion: doc.version,
    currentVersion: doc.version + 1,
    changedBy: e.staleBy == null ? null : HistoryUser(name: e.staleBy!.name),
  );
  final api = ref.read(historyApiProvider);
  final form = doc.toJson();
  final choice = await showAppDialog<ConflictChoice>(
    context,
    builder: (_) => ConflictDialog(
      info: info,
      objectTitle: '${e.meta.label} ${doc.number ?? ''}'.trim(),
      theirs: () => api.docDiff(doc.id!, from: doc.version),
      mine: () => api.docDiff(doc.id!, from: doc.version, doc: form),
    ),
  );
  if (choice == ConflictChoice.reload) await e.reload();
}
