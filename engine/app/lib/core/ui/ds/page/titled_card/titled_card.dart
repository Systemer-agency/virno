import 'package:material_ui/material_ui.dart';

import '../../buttons/button_style.dart';
import '../../tokens/ds_colors.dart';
import '../../tokens/ds_ground.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../lift_card/lift_card.dart';
import '../section_title/section_title.dart';

/// A tile with its title inside: dashboard panels, settings blocks, the result of
/// an import, a group of a section. The title row is a [SectionTitle] with an
/// optional icon and commands; the [child] lies under it with the [padding].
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
    this.done = false,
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
       mark = null,
       done = false;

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

  /// The card tells of a work that is done: it is green, with ink on it
  /// ([DsDoneGround]).
  final bool done;

  /// The room between the edge of the card and what is in it.
  static const double inset = 20;

  /// Padding of the title inside the tile.
  static const EdgeInsets titlePadding = EdgeInsets.fromLTRB(
    inset,
    DsSpace.xl,
    DsSpace.lg,
    DsSpace.md,
  );

  /// Padding of the body under the title.
  static const EdgeInsets bodyPadding = EdgeInsets.fromLTRB(
    inset,
    0,
    inset,
    inset,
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
  Widget build(BuildContext context) =>
      done ? DsDoneGround(child: Builder(builder: _build)) : _build(context);

  Widget _build(BuildContext context) {
    final Widget block;
    if (expandable) {
      final content = Theme(
        // The card provides the frame, so the tile draws no borders itself.
        data: Theme.of(context).copyWith(dividerColor: Colors.transparent),
        child: ExpansionTile(
          initiallyExpanded: initiallyExpanded,
          tilePadding: const EdgeInsetsDirectional.only(
            start: inset,
            end: DsSpace.lg,
          ),
          title: _title(context),
          expandedCrossAxisAlignment: CrossAxisAlignment.stretch,
          childrenPadding: padding,
          children: [child],
        ),
      );
      block = DsCard(
        margin: EdgeInsets.zero,
        clipBehavior: Clip.antiAlias,
        child: content,
      );
    } else {
      final content = Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          // A screen reader reads the title apart from the content; a card that is
          // one press is read as one.
          Semantics(
            container: onTap == null,
            child: Padding(padding: titlePadding, child: _title(context)),
          ),
          Padding(padding: padding, child: child),
        ],
      );
      block = onTap != null
          ? LiftCard(onTap: onTap, child: content)
          : DsCard(
              margin: EdgeInsets.zero,
              clipBehavior: Clip.antiAlias,
              color: done ? DsColors.of(context).brandGround : null,
              child: content,
            );
    }
    return width == null ? block : SizedBox(width: width, child: block);
  }
}
