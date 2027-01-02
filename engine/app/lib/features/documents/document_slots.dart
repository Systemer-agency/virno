import 'package:flutter/widgets.dart' show BuildContext;

import '../../core/modules/active_modules.dart';
import '../../core/modules/slot.dart';
import '../../core/ui/ds/ds.dart' show GlassIconData;
import 'document_extensions.dart';

/// What modules add to the generic document form: `documentForm.on(type, …)`
/// for one document type, `documentForm.add(…)` for every type. A module
/// contributes from its `<x>_contributions.dart`; the form reads
/// [documentExtensionsOf] and imports no module.
const documentForm = Slot<DocumentExtension>('documents.form');

/// What [modules] add to the form of a [type] document: the additions for every
/// type, then those for [type], each in module order (`lib/modules.dart`).
DocumentExtensions documentExtensionsOf(ActiveModules modules, String type) =>
    DocumentExtensions.merge([
      ...modules.of(documentForm),
      ...modules.of(documentForm, type),
    ]);

/// The picture of a document type that its module draws (`documentPicture.on`):
/// for the documents met every day. The rest have the picture of their section
/// (`documentPictureProvider`).
const documentPicture = Slot<GlassIconData>('documents.picture');

/// A command a module adds to the journal of its document type
/// (`documentJournal.on(type, …)`): something the accountant looks for among
/// the journal commands but the module does on its own page, such as «Імпорт
/// вхідних ПН і РК (XML)» in the journal of incoming tax invoices. The command
/// opens [location].
final class JournalCommand {
  const JournalCommand({
    required this.id,
    required this.label,
    required this.location,
    this.hint,
  });

  /// Unique among the commands of the journal (`action-<id>`).
  final String id;
  final String label;

  /// The route the command goes to (`/vat?tab=registry&action=…`).
  final String location;
  final String? hint;
}

/// What modules add to the journal of a document type ([JournalCommand]).
const documentJournal = Slot<JournalCommand>('documents.journal');

/// The commands [modules] add to the journal of [type], in the order of the
/// modules.
List<JournalCommand> journalCommandsOf(ActiveModules modules, String type) =>
    modules.of(documentJournal, type);

/// What to explain: the number [subject] (`field:avgDaily`,
/// `field:taxes/0/pdfo`, `total:total`) in version [version] of the document
/// [doc]; a `null` version means the current one.
typedef ExplanationTarget = ({String doc, String subject, int? version});

/// How a module of another edition opens the explanation of a number: the open
/// build computes and stores the traces but shows no card. The form offers the
/// explanation (the «?» of a field, a cell, a total or an entry, Shift+F1, the
/// «після запису» strip) only when a module contributes the opener, and only
/// where the server marks the number as explained.
final class ExplanationOpener {
  const ExplanationOpener({
    required this.label,
    required this.afterSave,
    required this.open,
  });

  /// The command name the accountant sees (the hint of the «?», the item of the
  /// entries menu): it comes with the module, not with the open build.
  final String label;

  /// The text of the strip on a form changed after a save that had explanations
  /// («… — після запису»; the save key is added).
  final String afterSave;

  /// Opens the explanation of [target] (a card of the cascade).
  final Future<void> Function(BuildContext context, ExplanationTarget target)
  open;
}

/// The explanation opener ([ExplanationOpener]): one module adds it for every
/// document type (`explanationOpener.add(…)`).
const explanationOpener = Slot<ExplanationOpener>('documents.explanation');

/// The opener that [modules] add; `null` if the build shows no explanations.
ExplanationOpener? explanationOpenerOf(ActiveModules modules) =>
    modules.of(explanationOpener).firstOrNull;
