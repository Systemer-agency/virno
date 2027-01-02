import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';

/// What of the program a phone shows now, for the chosen entry of [PhoneBar].
enum PhonePlace { desk, sections, journal }

/// The bar under the page of a phone, where a thumb reaches it: «Стіл»,
/// «Розділи», «+», «Журнал» and «Пошук». It replaces the side menu there, and its
/// «+» the search for the right section.
///
/// The bar is a white sheet with the entry of the open [place] on the colour of
/// the section. «+» is the one dark button; without [onCreate] (a user who only
/// reads) it is not there.
class PhoneBar extends StatelessWidget {
  const PhoneBar({
    super.key,
    required this.place,
    required this.onDesk,
    required this.onSections,
    required this.onJournal,
    required this.onSearch,
    this.onCreate,
  });

  /// `null` on a page that none of the entries opens.
  final PhonePlace? place;
  final VoidCallback onDesk;
  final VoidCallback onSections;
  final VoidCallback onJournal;
  final VoidCallback onSearch;
  final VoidCallback? onCreate;

  /// The height of the bar over the gesture line of the system.
  static const double height = 76;

  /// The height of an entry.
  static const double entry = 58;

  @override
  Widget build(BuildContext context) => DsSheetGround(
    child: Builder(
      builder: (context) {
        final scheme = Theme.of(context).colorScheme;
        final shape = DsShape.of(context);
        return Material(
          key: const Key('phone-bar'),
          color: scheme.surface,
          clipBehavior: Clip.antiAlias,
          shape: RoundedRectangleBorder(
            borderRadius: const BorderRadius.vertical(
              top: Radius.circular(DsRadius.card),
            ),
            side: shape.outlined
                ? BorderSide(color: scheme.outlineVariant)
                : BorderSide.none,
          ),
          child: SafeArea(
            top: false,
            child: SizedBox(
              height: height,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: DsSpace.md),
                child: FocusTraversalGroup(
                  child: Row(
                    children: [
                      _entry(
                        'phone-desk',
                        DsIcons.home,
                        'Стіл',
                        onDesk,
                        chosen: place == PhonePlace.desk,
                      ),
                      _entry(
                        'nav-menu',
                        DsIcons.tiles,
                        'Розділи',
                        onSections,
                        chosen: place == PhonePlace.sections,
                      ),
                      if (onCreate case final create?) _Create(onTap: create),
                      _entry(
                        'phone-journal',
                        DsIcons.journal,
                        'Журнал',
                        onJournal,
                        chosen: place == PhonePlace.journal,
                      ),
                      _entry(
                        'palette-button',
                        DsIcons.search,
                        'Пошук',
                        onSearch,
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        );
      },
    ),
  );

  Widget _entry(
    String id,
    IconData icon,
    String label,
    VoidCallback onTap, {
    bool chosen = false,
  }) => Expanded(
    child: _Entry(
      id: id,
      icon: icon,
      label: label,
      onTap: onTap,
      chosen: chosen,
    ),
  );
}

class _Entry extends StatelessWidget {
  const _Entry({
    required this.id,
    required this.icon,
    required this.label,
    required this.onTap,
    required this.chosen,
  });

  final String id;
  final IconData icon;
  final String label;
  final VoidCallback onTap;
  final bool chosen;

  @override
  Widget build(BuildContext context) {
    final ink = Theme.of(context).colorScheme.onSurface;
    final radius = BorderRadius.circular(DsRadius.card - DsSpace.sm);
    final caption = DsText.caption(context);
    return withSemanticsId(
      'action:$id',
      Semantics(
        selected: chosen,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.xxs),
          child: Material(
            color: chosen ? DsSectionScope.markOf(context) : Colors.transparent,
            borderRadius: radius,
            clipBehavior: Clip.antiAlias,
            child: TextButton(
              key: Key(id),
              onPressed: onTap,
              style: TextButton.styleFrom(
                foregroundColor: ink,
                minimumSize: const Size(0, PhoneBar.entry),
                fixedSize: const Size.fromHeight(PhoneBar.entry),
                padding: EdgeInsets.zero,
                shape: RoundedRectangleBorder(borderRadius: radius),
              ),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  ExcludeSemantics(
                    child: DuoIcon(icon, size: DsSize.iconLg, color: ink),
                  ),
                  const SizedBox(height: DsSpace.xxs),
                  // A word of the bar is never cut, whatever the size of text.
                  FittedBox(
                    fit: BoxFit.scaleDown,
                    child: Text(
                      label,
                      maxLines: 1,
                      style: chosen ? caption.strong : caption,
                    ),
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

class _Create extends StatelessWidget {
  const _Create({required this.onTap});

  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: DsSpace.xxs),
    child: withSemanticsId(
      'action:phone-create',
      FilledButton(
        key: const Key('phone-create'),
        onPressed: onTap,
        style: FilledButton.styleFrom(
          minimumSize: const Size.square(PhoneBar.entry),
          padding: EdgeInsets.zero,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(DsRadius.card - DsSpace.sm),
          ),
        ),
        child: const Icon(
          DsIcons.add,
          size: DsSize.iconTitle,
          semanticLabel: 'Створити',
        ),
      ),
    ),
  );
}
