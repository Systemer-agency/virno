import 'package:material_ui/material_ui.dart';

/// Text truncated with an ellipsis that shows in full on hover when (and only
/// when) it does not fit. An explicit [tooltip] is always shown. The semantics
/// tree says the text once: the tooltip of truncated text, which repeats it, is
/// excluded.
class OverflowText extends StatelessWidget {
  const OverflowText(
    this.text, {
    super.key,
    this.style,
    this.maxLines = 1,
    this.textAlign,
    this.tooltip,
    this.wrapStyle,
  });

  final String text;
  final TextStyle? style;
  final int maxLines;
  final TextAlign? textAlign;
  final String? tooltip;

  /// A smaller style for text that does not fit [maxLines]: the text then gets
  /// one more line in this style before it is cut off (the name of a report in
  /// the header of its page). `null`: it is just cut off.
  final TextStyle? wrapStyle;

  @override
  Widget build(BuildContext context) {
    final label = Text(
      text,
      maxLines: maxLines,
      overflow: TextOverflow.ellipsis,
      textAlign: textAlign,
      style: style,
    );
    final explicit = tooltip;
    if (explicit != null && explicit.isNotEmpty) {
      return Tooltip(message: explicit, child: label);
    }
    if (text.isEmpty) return label;
    return LayoutBuilder(
      builder: (context, constraints) {
        if (!constraints.hasBoundedWidth) return label;
        bool overflows(TextStyle? style, int lines) {
          final painter = TextPainter(
            text: TextSpan(
              text: text,
              style: DefaultTextStyle.of(context).style.merge(style),
            ),
            maxLines: lines,
            textDirection: Directionality.of(context),
            textScaler: MediaQuery.textScalerOf(context),
          )..layout(maxWidth: constraints.maxWidth);
          final exceeded = painter.didExceedMaxLines;
          painter.dispose();
          return exceeded;
        }

        if (!overflows(style, maxLines)) return label;
        final Text shown;
        if (wrapStyle case final wrapped?) {
          shown = Text(
            text,
            maxLines: maxLines + 1,
            overflow: TextOverflow.ellipsis,
            textAlign: textAlign,
            style: wrapped,
          );
          if (!overflows(wrapped, maxLines + 1)) return shown;
        } else {
          shown = label;
        }
        // The tooltip repeats the text, so it is excluded from semantics: the
        // text is said once, whatever the column width (otherwise a script in
        // the browser reads «301 Каса\n301 Каса» from a narrow cell).
        return Tooltip(message: text, excludeFromSemantics: true, child: shown);
      },
    );
  }
}
