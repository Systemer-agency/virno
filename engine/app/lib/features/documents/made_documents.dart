import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/reload_on_changes.dart';
import '../../core/ui/actions/push_page.dart';
import '../../shell/routes.dart';

/// A screen that shows the documents it has just created and holds them in its
/// own state (the import of a statement or of the Z-reports of a cash
/// register): their statuses follow the documents. Otherwise a document opened
/// from the list and posted would stay «Чернетка» there.
///
/// The screen calls [followMade] in its `build` and opens a document with
/// [openMade]. A list read by a provider uses `reloadOnChanges` instead.
mixin MadeDocuments<W extends ConsumerStatefulWidget> on ConsumerState<W> {
  /// The documents shown, by their ids.
  List<String> get madeDocuments;

  /// Reads the documents [ids] again and shows them.
  Future<void> rereadMade(List<String> ids);

  /// At most this many documents are read again on the way back from one of
  /// them; of a longer list, only the one that was open.
  static const rereadMost = 200;

  final _changed = <String>{};

  /// Follows the changes of the documents shown, a colleague's too; many
  /// changes of one answer of the server are read together.
  void followMade() => followChangesOnScreen(ref, (c) => c.isDocument, (c) {
    final id = c.id;
    if (id == null || !madeDocuments.contains(id)) return;
    _changed.add(id);
    if (_changed.length == 1) scheduleMicrotask(_readChanged);
  });

  void _readChanged() {
    final ids = _changed.toList();
    _changed.clear();
    if (mounted) unawaited(rereadMade(ids));
  }

  /// Opens the document [id] over the screen. On the way back the list is read
  /// again: a screen under another page receives no changes, and more than this
  /// one document may have been written meanwhile.
  Future<void> openMade(String id) async {
    await pushPage<void>(context, AppRoutes.document(id));
    if (!mounted) return;
    final shown = madeDocuments;
    await rereadMade(shown.length <= rereadMost ? shown : [id]);
  }
}
