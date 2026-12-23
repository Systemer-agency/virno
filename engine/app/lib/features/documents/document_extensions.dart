import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/models/models.dart';
import '../../core/ui/actions/app_action.dart';
import 'document_editor.dart';

/// What an extension of the document form sees: the document being edited, the
/// metadata of its type, its editor and whether the form is read-only.
/// [context] and [ref] are those of the form, for dialogs, navigation and the
/// API. [ensureSaved] saves a new or changed document first (`false` if it
/// could not be saved; the form says why). [preparedKey] is the one-time key of
/// the initial body if the form was opened with one
/// (`TargetOpener.openDocument`); `null` for an ordinary form.
class DocumentFormContext {
  const DocumentFormContext({
    required this.context,
    required this.ref,
    required this.editor,
    required this.readOnly,
    required this.ensureSaved,
    this.preparedKey,
  });

  final BuildContext context;
  final WidgetRef ref;
  final DocumentEditor editor;
  final bool readOnly;
  final Future<bool> Function() ensureSaved;

  /// The key of the initial body the form was opened with (also set on the page
  /// of the document saved from it); `null` if it was not. An extension may use
  /// it to mark such a form (a strip «check before saving»).
  final String? preparedKey;

  /// The form was opened with an initial body ([preparedKey]).
  bool get prepared => preparedKey != null;

  /// A copy of the context for a part that watches the server itself (a
  /// `Consumer` around «⋮»): what an extension watches through [ref] rebuilds
  /// only that part, not the whole form.
  DocumentFormContext withRef(WidgetRef ref) => DocumentFormContext(
    context: context,
    ref: ref,
    editor: editor,
    readOnly: readOnly,
    ensureSaved: ensureSaved,
    preparedKey: preparedKey,
  );

  Document get doc => editor.doc!;
  DocumentTypeMeta get meta => editor.meta;
}

/// A «⋮» (Інші дії) entry that a module adds to the form. Its key is `Key(id)`
/// and its semantics `action:<id>` (a harness and Playwright find it by these).
/// With [onPressed] `null` it is shown but unavailable.
class DocumentMenuEntry {
  const DocumentMenuEntry({
    required this.id,
    required this.label,
    required this.icon,
    this.onPressed,
  });

  final String id;
  final String label;
  final IconData icon;
  final VoidCallback? onPressed;
}

/// What one module adds to the generic document form, instead of a branch on
/// the type code in the form. A module contributes it to the slot
/// `documentForm` (`document_slots.dart`) from its `<x>_contributions.dart`:
/// with `documentForm.on(type, …)` for one document type, with
/// `documentForm.add(…)` for every type. Every part is optional; the form, not
/// the module, decides where each one goes.
class DocumentExtension {
  const DocumentExtension({
    this.actions,
    this.statusBanner,
    this.banner,
    this.wrap,
    this.menu,
  });

  /// More buttons of the title bar, after the commands of the module.
  final List<AppAction> Function(DocumentFormContext ctx)? actions;

  /// A strip about the state of the document outside the books (its
  /// registration in ЄРПН). It goes right after the notes of a service document
  /// and of a closed period, before the state in the books; `null` if this
  /// document has none.
  final Widget? Function(DocumentFormContext ctx)? statusBanner;

  /// A strip above the header, after the notes of the form (who else has it
  /// open, explanations after the save) and before its errors and warnings;
  /// `null` if this document has none.
  final Widget? Function(DocumentFormContext ctx)? banner;

  /// Wraps the body of the form (the fields and the table parts).
  final Widget Function(DocumentFormContext ctx, Widget body)? wrap;

  /// More entries of «⋮» (Інші дії), after «Ввести на підставі» and before
  /// the help.
  final List<DocumentMenuEntry> Function(DocumentFormContext ctx)? menu;
}

/// What every module adds to the form of one document type, merged
/// ([DocumentExtensions.merge]) in the order of the additions: the order of the
/// modules in `lib/modules.dart`, with the additions for every type before
/// those for the type (`documentExtensionsOf`, `document_slots.dart`).
final class DocumentExtensions {
  /// The additions in [all], in their order.
  DocumentExtensions.merge(Iterable<DocumentExtension> all)
    : _all = List.unmodifiable(all);

  final List<DocumentExtension> _all;

  /// The buttons of every addition, one after another.
  List<AppAction> actions(DocumentFormContext ctx) => [
    for (final e in _all) ...?e.actions?.call(ctx),
  ];

  /// The status strips of every addition that has one for this document.
  List<Widget> statusBanners(DocumentFormContext ctx) => [
    for (final e in _all) ?e.statusBanner?.call(ctx),
  ];

  /// The strips of every addition that has one for this document.
  List<Widget> banners(DocumentFormContext ctx) => [
    for (final e in _all) ?e.banner?.call(ctx),
  ];

  /// Wraps [body] in every addition: the first one is innermost and the last
  /// one outermost.
  Widget wrap(DocumentFormContext ctx, Widget body) {
    var out = body;
    for (final e in _all) {
      if (e.wrap case final w?) out = w(ctx, out);
    }
    return out;
  }

  /// The entries of «⋮» of every addition, one after another.
  List<DocumentMenuEntry> menu(DocumentFormContext ctx) => [
    for (final e in _all) ...?e.menu?.call(ctx),
  ];
}
