import 'package:material_ui/material_ui.dart';

import '../../../overflow_text/overflow_text.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../icon_mark/icon_mark.dart';

/// The title of a section, a card or a panel: one role ([DsText.title]) for
/// every such heading. [SectionTitle.minor] is a group label inside a titled
/// section («Таблиця», «Пропущено»).
///
/// [maxLines] applies on screens wider than a phone, where the rest is cut with
/// «…». On a phone ([DsBreakpoint.isPhone]) the title wraps onto as many lines
/// as it needs, since a cut «Склад звітності: мале підприємст…» would leave the
/// accountant guessing the rest.
class SectionTitle extends StatelessWidget {
  const SectionTitle(
    this.text, {
    super.key,
    this.icon,
    this.trailing = const [],
    this.maxLines = 1,
    this.mark,
  }) : minor = false;

  const SectionTitle.minor(
    this.text, {
    super.key,
    this.icon,
    this.trailing = const [],
    this.maxLines = 1,
  }) : minor = true,
       mark = null;

  final String text;

  /// A pictogram before the title: on a small block of the accent, or, in a
  /// [SectionTitle.minor], alone in the primary colour.
  final IconData? icon;

  /// Commands at the right end of the title row (dense icon buttons).
  final List<Widget> trailing;
  final int maxLines;
  final bool minor;

  /// A graphic mark shown instead of the text: the program logo on the login
  /// card (`BrandLogo`). The text is then what a screen reader announces.
  final Widget? mark;

  /// The style of the title (for a heading that is not a plain string).
  static TextStyle styleOf(BuildContext context, {bool minor = false}) =>
      minor ? DsText.strong(context) : DsText.title(context);

  @override
  Widget build(BuildContext context) {
    final width = MediaQuery.maybeSizeOf(context)?.width;
    final phone = width != null && DsBreakpoint.isPhone(width);
    // A title cut wider than a phone is whole on hover.
    final Widget label = switch (mark) {
      final m? => Align(
        alignment: AlignmentDirectional.centerStart,
        child: Semantics(
          label: text,
          child: ExcludeSemantics(child: m),
        ),
      ),
      null when phone => Text(text, style: styleOf(context, minor: minor)),
      null => OverflowText(
        text,
        maxLines: maxLines,
        style: styleOf(context, minor: minor),
      ),
    };
    if (icon == null && trailing.isEmpty) return label;
    return Row(
      children: [
        if (icon case final i?) ...[
          if (minor)
            Icon(
              i,
              size: DsSize.iconMd,
              color: Theme.of(context).colorScheme.primary,
            )
          else
            IconMark(i),
          const SizedBox(width: DsSpace.md),
        ],
        Expanded(child: label),
        ...trailing,
      ],
    );
  }
}
