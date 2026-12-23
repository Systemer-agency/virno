import 'package:material_ui/material_ui.dart';

import '../../../../format/search_text.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';

/// Text with the parts a search found in it highlighted: a result of the help
/// search, a match under a reference field, a command of Ctrl+K. All such lists
/// look the same: the found letters are bold on the
/// [ColorScheme.tertiaryContainer] fill, so «звітдос» shows «**Звіт** служби
/// **дос**тавки», which explains why this row was found.
///
/// On the row under the cursor ([selected]) the fill is the strong
/// [ColorScheme.tertiary] with [ColorScheme.onTertiary] letters: the selection
/// of a list (`GridStyle.selectionColor`, the primary container) is as light as
/// the tertiary container in every theme, so there the found part would stand
/// out by its weight alone. Both pairs are in the contrast table of the themes.
///
/// [ranges] are `(start, end)` pairs in [text], sorted; those outside the text
/// or overlapping an earlier one are skipped. [MatchText.query] takes them from
/// [searchMatch], the shared rule of the client's searches.
class MatchText extends StatelessWidget {
  const MatchText(
    this.text, {
    super.key,
    this.ranges = const [],
    this.selected = false,
    this.style,
    this.maxLines,
    this.overflow,
  });

  /// [text] with what [query] matches in it highlighted ([searchMatch]);
  /// `fuzzy: false` highlights only parts of words (for a server search that
  /// found the row by parts of words).
  MatchText.query(
    this.text,
    String query, {
    super.key,
    bool fuzzy = true,
    this.selected = false,
    this.style,
    this.maxLines,
    this.overflow,
  }) : ranges = searchMatch(text, query, fuzzy: fuzzy)?.ranges ?? const [];

  final String text;
  final List<(int, int)> ranges;

  /// The text is on the row under the cursor of a list: the strong look
  /// of [markStyle].
  final bool selected;

  /// The style of the whole text; the highlight is laid over it.
  final TextStyle? style;
  final int? maxLines;
  final TextOverflow? overflow;

  /// The look of a found part, on top of the text style; `selected` is for the
  /// row under the cursor, where the selection colour is underneath.
  static TextStyle markStyle(BuildContext context, {bool selected = false}) {
    final scheme = Theme.of(context).colorScheme;
    return TextStyle(
      fontWeight: DsFontWeight.strong,
      color: selected ? scheme.onTertiary : scheme.onTertiaryContainer,
      backgroundColor: selected ? scheme.tertiary : scheme.tertiaryContainer,
    );
  }

  /// [text] as spans with [ranges] in [markStyle]: for a paragraph that
  /// holds more than the found text (`Text.rich`).
  static TextSpan span(
    BuildContext context,
    String text,
    List<(int, int)> ranges, {
    TextStyle? style,
    bool selected = false,
  }) {
    final mark = markStyle(context, selected: selected);
    final spans = <TextSpan>[];
    var at = 0;
    for (final (a, b) in ranges) {
      if (a < at || b <= a || b > text.length) continue;
      if (a > at) spans.add(TextSpan(text: text.substring(at, a)));
      spans.add(TextSpan(text: text.substring(a, b), style: mark));
      at = b;
    }
    if (at < text.length) spans.add(TextSpan(text: text.substring(at)));
    return TextSpan(style: style, children: spans);
  }

  @override
  Widget build(BuildContext context) => Text.rich(
    span(
      context,
      text,
      ranges,
      style: style ?? DsText.body(context),
      selected: selected,
    ),
    maxLines: maxLines,
    overflow: overflow,
  );
}
