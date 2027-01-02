import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/models/sections.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../documents/document_picture.dart';
import '../workspace_actions/workspace_actions.dart';

/// What the user chose in [CreateSheet].
sealed class CreateSheetChoice {
  const CreateSheetChoice();
}

/// An action «Створити» of the section.
final class CreateSheetAction extends CreateSheetChoice {
  const CreateSheetAction(this.action);

  final WorkspaceAction action;
}

/// «Усі види документів…»: every document type in the section that the user may
/// create, as Ins offers them on the desktop.
final class CreateSheetAllTypes extends CreateSheetChoice {
  const CreateSheetAllTypes();
}

/// «Створити» of a phone: the «+» of the bar under the page and «Ще N» of a
/// section open it over the page — the main actions of the area in the order of
/// the metadata, a row of [DsWorkspace.touchRow] each (the picture of the
/// document, the name, the line under it, «›»), and last «Усі види документів…»
/// when the section has document types to create. No keys on the rows: the sheet
/// is a finger's (the keys 1…5 act on the page).
///
/// It is a dialog of the app (`showAppDialog`): on a phone it slides up over
/// the whole window with «Назад»; the system «назад» and Esc close it too. It
/// pops the [CreateSheetChoice]; `null`: nothing.
class CreateSheet extends ConsumerWidget {
  const CreateSheet({super.key, required this.actions, required this.allTypes});

  final List<WorkspaceAction> actions;

  /// Whether to offer «Усі види документів…».
  final bool allTypes;

  @override
  Widget build(BuildContext context, WidgetRef ref) => AppDialog(
    key: const Key('ws-create-sheet'),
    title: workspaceActionsVerb(actions),
    size: DialogSize.medium,
    dismiss: DialogDismiss.close,
    padded: false,
    semanticsId: 'ws-create',
    child: ArrowFocus(
      order: ArrowFocusOrder.reading,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          for (final (i, a) in actions.indexed)
            _SheetRow(
              key: Key('ws-create-${a.code}'),
              semanticsId: 'tile:create.${a.code}',
              icon: workspaceActionIcon(a.target),
              picture: workspaceActionPicture(
                a.target,
                ref.watch(documentPictureProvider),
              ),
              label: a.label,
              hint: a.hint,
              autofocus: i == 0,
              onTap: () => Navigator.of(context).pop(CreateSheetAction(a)),
            ),
          if (allTypes) ...[
            if (actions.isNotEmpty) const Divider(height: 1),
            _SheetRow(
              key: const Key('ws-create-all'),
              semanticsId: 'action:ws-create-all',
              icon: DsIcons.journal,
              label: 'Усі види документів…',
              autofocus: actions.isEmpty,
              onTap: () =>
                  Navigator.of(context).pop(const CreateSheetAllTypes()),
            ),
          ],
        ],
      ),
    ),
  );
}

class _SheetRow extends StatelessWidget {
  const _SheetRow({
    super.key,
    required this.icon,
    required this.label,
    required this.onTap,
    required this.semanticsId,
    this.picture,
    this.hint,
    this.autofocus = false,
  });

  final IconData icon;
  final GlassIconData? picture;
  final String label;
  final String? hint;
  final VoidCallback onTap;
  final String semanticsId;
  final bool autofocus;

  static const double _picture = 36;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return withSemanticsId(
      semanticsId,
      Semantics(
        button: true,
        label: label,
        excludeSemantics: true,
        onTap: onTap,
        child: InkWell(
          autofocus: autofocus,
          onTap: onTap,
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: DsWorkspace.touchRow),
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: DsSpace.xl,
                vertical: DsSpace.sm,
              ),
              child: Row(
                children: [
                  SizedBox.square(
                    dimension: _picture,
                    child: Center(
                      child: switch (picture) {
                        final picture? => GlassIcon(picture, size: _picture),
                        null => Icon(
                          icon,
                          size: DsSize.iconLg,
                          color: scheme.primary,
                        ),
                      },
                    ),
                  ),
                  const SizedBox(width: DsSpace.xl),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(label, style: DsText.strong(context)),
                        if (hint case final h? when h.isNotEmpty)
                          Text(h, style: DsText.captionMuted(context)),
                      ],
                    ),
                  ),
                  Icon(
                    DsIcons.chevronRight,
                    size: DsSize.iconLg,
                    color: scheme.onSurfaceVariant,
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
