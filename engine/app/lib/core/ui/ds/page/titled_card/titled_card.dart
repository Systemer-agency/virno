import 'package:material_ui/material_ui.dart';

import '../../buttons/button_style.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../lift_card/lift_card.dart';
import '../section_title/section_title.dart';

/// A sheet with a title over it: dashboard panels, settings blocks, the result of
/// an import, a group of a section. The title row is a [SectionTitle] with an
/// optional icon and commands. As the heading of a page of a register, it stands
/// on the paper, over the line of ink that starts the sheet; the [child] lies on
/// the sheet with the [padding].
///
/// [expandable] lets the card collapse to its title (a form of the financial
/// statements): the title row then toggles it, by click or by Enter / Space on
/// the focused title.
class TitledCard extends StatelessWidget {
  const TitledCard({
    super.key,
    required this.title,
    required this.child,
    this.icon,
    this.subtitle,
    this.actions = const [],
    this.padding = TitledCard.bodyPadding,
    this.width,
    this.onTap,
    this.mark,
  }) : expandable = false,
       initiallyExpanded = false;

  /// A card that shows only its title until it is opened.
  const TitledCard.expandable({
    super.key,
    required this.title,
    required this.child,
    this.icon,
    this.subtitle,
    this.actions = const [],
    this.padding = TitledCard.bodyPadding,
    this.width,
    this.initiallyExpanded = false,
  }) : expandable = true,
       onTap = null,
       mark = null;

  final String title;
  final Widget child;
  final IconData? icon;

  /// A graphic mark shown instead of the title text: the program logo on the
  /// login card ([SectionTitle.mark]). [title] is then what a screen reader
  /// announces.
  final Widget? mark;

  /// A muted line under the title (edition, unit, counts).
  final String? subtitle;

  /// Commands at the right end of the title row: `ToolbarIconButton(dense:
  /// true)`, a small text button.
  final List<Widget> actions;
  final EdgeInsetsGeometry padding;

  /// A fixed width (for cards in a wrap); `null` takes the width of the parent.
  final double? width;
  final bool expandable;
  final bool initiallyExpanded;

  /// Opens what the card represents (a search hit); the whole card is the tap
  /// target.
  final VoidCallback? onTap;

  /// The room between the title and the sheet under it.
  static const EdgeInsets titlePadding = EdgeInsets.only(bottom: DsSpace.xs);

  /// Padding of the title inside a sheet that is one press ([onTap]).
  static const EdgeInsets insideTitlePadding = EdgeInsets.fromLTRB(
    DsSpace.xl,
    DsSpace.lg,
    DsSpace.md,
    0,
  );

  /// Padding of the body on the sheet.
  static const EdgeInsets bodyPadding = EdgeInsets.fromLTRB(
    DsSpace.xl,
    DsSpace.lg,
    DsSpace.xl,
    DsSpace.xl,
  );

  /// Height the title row reserves even without commands, so cards in a
  /// row keep their titles on one line.
  static const double titleMinHeight = DsSize.iconButtonDense;

  Widget _title(BuildContext context) {
    final heading = DsButtonStyle.inTitle(
      context,
      SectionTitle(title, icon: icon, trailing: actions, mark: mark),
    );
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: titleMinHeight),
      child: subtitle == null
          ? Align(alignment: AlignmentDirectional.centerStart, child: heading)
          : Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: [
                heading,
                Text(subtitle!, style: DsText.captionMuted(context)),
              ],
            ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final Widget block;
    if (expandable) {
      final content = Theme(
        // The card provides the frame, so the tile draws no borders itself.
        data: Theme.of(context).copyWith(dividerColor: Colors.transparent),
        child: ExpansionTile(
          initiallyExpanded: initiallyExpanded,
          tilePadding: const EdgeInsetsDirectional.only(
            start: DsSpace.xl,
            end: DsSpace.lg,
          ),
          title: _title(context),
          expandedCrossAxisAlignment: CrossAxisAlignment.stretch,
          childrenPadding: padding,
          children: [child],
        ),
      );
      block = Card(
        margin: EdgeInsets.zero,
        clipBehavior: Clip.antiAlias,
        child: content,
      );
    } else if (onTap != null) {
      block = LiftCard(
        onTap: onTap,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Padding(padding: insideTitlePadding, child: _title(context)),
            Padding(padding: padding, child: child),
          ],
        ),
      );
    } else {
      block = Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Padding(padding: titlePadding, child: _title(context)),
          Card(
            margin: EdgeInsets.zero,
            clipBehavior: Clip.antiAlias,
            child: Padding(padding: padding, child: child),
          ),
        ],
      );
    }
    return width == null ? block : SizedBox(width: width, child: block);
  }
}
