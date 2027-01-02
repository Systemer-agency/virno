import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/sections.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../features/auth/auth_controller.dart';
import '../../../features/auth/user_chip.dart';
import '../side_navigation/side_navigation.dart';

/// «Розділи» of a phone: the side menu as a page of tiles, each on the colour of
/// its section, two in a row. The tile of the open section has an ink frame.
///
/// An entry is the same as in the menu: `section:<code>` in the semantics tree,
/// `nav-<code>` by key. [loadError] with «Повторити» stands in place of a menu
/// that did not come.
class SectionTiles extends ConsumerWidget {
  const SectionTiles({
    super.key,
    required this.sections,
    required this.selected,
    required this.onSelect,
    this.loadError,
    this.onRetry,
  });

  final List<SectionInfo> sections;
  final String? selected;
  final ValueChanged<SectionInfo> onSelect;
  final Object? loadError;
  final VoidCallback? onRetry;

  /// The least height of a tile; enlarged text makes it taller.
  static const double tileHeight = 70;

  /// The picture of a section in its tile.
  static const double picture = 44;

  /// The narrowest tile that holds a picture and a name side by side.
  static const double leastWidth = 150;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final user = ref.watch(currentUserProvider);
    return DsPageGround(
      section: DsSectionKind.desk,
      child: Builder(
        builder: (context) => Material(
          color: DsColors.of(context).page,
          child: SafeArea(
            bottom: false,
            child: LayoutBuilder(
              builder: (context, box) {
                final scale = MediaQuery.textScalerOf(context).scale(1);
                const gutter = DsSpace.lg;
                final columns =
                    (box.maxWidth - 2 * gutter) / 2 >= leastWidth * scale
                    ? 2
                    : 1;
                return ListView(
                  padding: const EdgeInsets.all(gutter),
                  children: [
                    Padding(
                      padding: const EdgeInsets.fromLTRB(
                        DsSpace.xs,
                        DsSpace.md,
                        DsSpace.xs,
                        DsSpace.xl,
                      ),
                      child: Semantics(
                        header: true,
                        child: Text('Розділи', style: DsText.headline(context)),
                      ),
                    ),
                    if (sections.isEmpty)
                      NavStatus(error: loadError, onRetry: onRetry),
                    for (var i = 0; i < sections.length; i += columns)
                      Padding(
                        padding: const EdgeInsets.only(bottom: DsSpace.md),
                        child: IntrinsicHeight(
                          child: Row(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              // The last of an odd number takes the row.
                              for (final (c, s)
                                  in sections
                                      .skip(i)
                                      .take(columns)
                                      .indexed) ...[
                                if (c > 0) const SizedBox(width: DsSpace.md),
                                Expanded(
                                  child: _Tile(
                                    section: s,
                                    selected: s.code == selected,
                                    onTap: () => onSelect(s),
                                  ),
                                ),
                              ],
                            ],
                          ),
                        ),
                      ),
                    if (user != null)
                      Align(
                        alignment: AlignmentDirectional.centerStart,
                        child: withSemanticsId(
                          'action:nav-logout',
                          TextButton.icon(
                            key: const Key('nav-logout'),
                            onPressed: () =>
                                unawaited(UserChip.logout(context, ref)),
                            icon: const Icon(DsIcons.logOut),
                            label: const Text('Вийти'),
                          ),
                        ),
                      ),
                  ],
                );
              },
            ),
          ),
        ),
      ),
    );
  }
}

class _Tile extends StatelessWidget {
  const _Tile({
    required this.section,
    required this.selected,
    required this.onTap,
  });

  final SectionInfo section;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final kind = sectionKind(section);
    final ink = Builder(
      builder: (context) => InkWell(
        key: Key('nav-${section.code}'),
        onTap: onTap,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: SectionTiles.tileHeight),
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: DsSpace.md,
              vertical: DsSpace.md,
            ),
            child: Row(
              children: [
                GlassIcon(
                  sectionPicture(section),
                  size: SectionTiles.picture,
                  faded: !section.visible,
                ),
                const SizedBox(width: DsSpace.md),
                Expanded(
                  child: Text(
                    section.label,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: DsText.strong(context).copyWith(
                      fontStyle: section.visible ? null : FontStyle.italic,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    final tile = kind == DsSectionKind.desk
        // The page itself has the colour of the desk.
        ? DsCard(
            margin: EdgeInsets.zero,
            clipBehavior: Clip.antiAlias,
            child: ink,
          )
        : DsBandCard(section: kind, child: ink);
    return withSemanticsId(
      'section:${section.code}',
      Semantics(
        selected: selected,
        child: DecoratedBox(
          position: DecorationPosition.foreground,
          decoration: selected
              ? ShapeDecoration(
                  shape: RoundedRectangleBorder(
                    borderRadius: BorderRadius.circular(
                      DsShape.of(context).radiusCard,
                    ),
                    side: BorderSide(
                      color: Theme.of(context).colorScheme.onSurface,
                      width: DsLine.block,
                    ),
                  ),
                )
              : const BoxDecoration(),
          child: tile,
        ),
      ),
    );
  }
}
