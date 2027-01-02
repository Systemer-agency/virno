import 'package:material_ui/material_ui.dart';

import '../field_style.dart';
import '../../../overflow_text/overflow_text.dart';

/// The value line inside an `InputDecorator`: the same style, line box and
/// single-line behaviour as the text of a `TextField`.
class DsFieldText extends StatelessWidget {
  const DsFieldText(this.text, {super.key, this.textAlign, this.link = false});

  final String text;
  final TextAlign? textAlign;

  /// Underlines the value: a press on it opens what it names.
  final bool link;

  /// One line; a value longer than the field is whole on hover.
  @override
  Widget build(BuildContext context) => OverflowText(
    text,
    textAlign: textAlign,
    style: link
        ? DsFieldStyle.textOf(context)
              .copyWith(decoration: TextDecoration.underline)
        : DsFieldStyle.textOf(context),
  );
}
