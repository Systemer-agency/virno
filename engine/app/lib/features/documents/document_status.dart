import 'package:material_ui/material_ui.dart';

import '../../core/models/document.dart';
import '../../core/models/server_enums.g.dart';
import '../../core/models/server_notice.dart';
import '../../core/ui/ds/ds.dart';

/// Label of a document marked for deletion.
const deletionMarkLabel = 'Позначено на вилучення';

/// The label of a damaged document in the journal and in «Пов'язані документи».
const damagedLabel = 'Пошкоджено';

/// What is damaged in a document and what to do: the fields with their messages
/// ([damaged] is the document's `damaged`).
String damagedHint(List<ServerNotice> damaged) => [
  for (final m in damaged) m.message,
  'Відкрийте документ, виправте поля й запишіть його',
].join('\n');

/// The confirmation question before a document is marked for deletion, shared
/// by the form, the journal and every list that marks documents. It depends on
/// the state of the document: for a posted one it says that the posting is
/// cancelled with its movements; a draft has nothing posted, so it says only
/// that the document is marked. [name], such as «Реалізація товарів і послуг
/// РН-000012 від 15.03.2026», is given where the document is not the one open.
/// The type's own question (`CommandMeta.confirm` of `MARK_DELETION`) is the
/// same for every document, so it is not asked.
String deletionMarkQuestion({required bool posted, String? name}) {
  final doc = name == null ? 'Документ' : 'Документ $name';
  return posted
      ? '$doc проведений: його проведення буде скасовано, рухи на рахунках '
            'і в регістрах — теж.'
      : '$doc буде позначено на вилучення.';
}

/// How a document status looks: posted reads as done ([StatusTone.success]), a
/// draft is neutral ([StatusTone.neutral], never red), and marked for deletion
/// is [StatusTone.error].
StatusLook docStatusLook(DocStatus status, {bool deletionMark = false}) =>
    deletionMark
    ? const StatusLook(
        StatusTone.error,
        Icons.delete_outline,
        deletionMarkLabel,
      )
    : switch (status) {
        DocStatus.posted => StatusLook(
          StatusTone.success,
          Icons.check_circle,
          status.label,
        ),
        DocStatus.draft => StatusLook(
          StatusTone.neutral,
          Icons.edit_note,
          status.label,
        ),
      };

/// The status of a document, wherever it is shown: the form header, related
/// documents, journals (with [iconOnly] in the «Стан» column, where the label
/// is the tooltip) and section lists.
class DocStatusBadge extends StatelessWidget {
  const DocStatusBadge({
    super.key,
    required this.status,
    this.deletionMark = false,
    this.iconOnly = false,
    this.withTooltip = true,
    this.prominent = false,
  });

  final DocStatus status;
  final bool deletionMark;
  final bool iconOnly;

  /// The status in the document title bar: a filled pill in the status tone if
  /// the theme has `DsShape.statusPills` («chek chek»), so «Проведено» and
  /// «Чернетка» are visible at a glance; a coloured label otherwise.
  final bool prominent;

  /// `false` where the surrounding place has its own tooltip (such as a grid
  /// column).
  final bool withTooltip;

  @override
  Widget build(BuildContext context) {
    final look = docStatusLook(status, deletionMark: deletionMark);
    if (prominent && !iconOnly && DsShape.of(context).statusPills) {
      return StatusPill.of(look);
    }
    return StatusBadge.of(
      look,
      iconOnly: iconOnly,
      tooltip: withTooltip ? look.label : '',
    );
  }
}

/// The snack bar text after posting: «Документ проведено», plus the warnings of
/// the posted document, if any, and what the posting filled itself
/// (`choiceNotices`, such as «Договір не вказано — створено «Основний
/// договір…»» and the advance under another contract of the counterparty).
/// Ctrl+Enter posts and closes the form, so otherwise «Використано 94,14 %
/// ліміту доходу 3 групи…» would be seen only by opening the document again,
/// and the notices would be lost with the form. Warnings never block posting;
/// the form shows the same text. Each notice is whole on one line
/// ([ServerNotice.line]: the message, why and what to do).
String postedMessage(Document doc) {
  final warnings = <String>{
    for (final w in doc.warnings)
      if (w.line.isNotEmpty) w.line,
  };
  final notices = <String>{
    for (final n in doc.choiceNotices)
      if (n.line.isNotEmpty) n.line,
  };
  final head = warnings.isEmpty
      ? 'Документ проведено'
      : 'Документ проведено з попередженням: ${warnings.join('; ')}';
  return notices.isEmpty ? head : '$head\n${notices.join('\n')}';
}

/// Shows [postedMessage] of [doc]: a warning snack bar if the posted document
/// has warnings or fields the posting filled itself, an ordinary one otherwise.
/// It replaces the snack bar about filled fields that the form showed on save
/// (`DocumentEditor.onChoiceNotices`), because it repeats that text: one
/// message, not the same text twice.
void showPostedSnack(BuildContext context, Document doc) => showSnack(
  context,
  postedMessage(doc),
  tone: doc.warnings.isEmpty && doc.choiceNotices.isEmpty
      ? StatusTone.info
      : StatusTone.warning,
  replace: doc.choiceNotices.isNotEmpty,
);
