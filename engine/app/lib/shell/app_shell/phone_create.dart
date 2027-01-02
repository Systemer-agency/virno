import '../../core/models/sections.dart';
import '../../core/models/target.dart';
import '../../core/ui/ds/tokens/ds_sections.dart';

/// What «+» of the phone bar offers: the documents of the [open] section. On the
/// desk, and in a section that makes none, those of every day: the first document
/// of each of the [visible] sections, as the server orders them.
List<WorkspaceAction> phoneCreateActions(
  SectionInfo? open,
  List<SectionInfo> visible,
) {
  final own = open == null || sectionKind(open) == _desk
      ? const <WorkspaceAction>[]
      : _documents(open).toList();
  if (own.isNotEmpty) return own;
  final types = <String>{};
  return [
    for (final s in visible)
      if (sectionKind(s) != _desk)
        if (_documents(s).firstOrNull case final action?
            when types.add(action.documentType ?? action.code))
          action,
  ];
}

const _desk = DsSectionKind.desk;

Iterable<WorkspaceAction> _documents(SectionInfo section) =>
    (section.workspace?.actions ?? const <WorkspaceAction>[]).where(
      (a) => a.target is NewDocumentTarget,
    );
