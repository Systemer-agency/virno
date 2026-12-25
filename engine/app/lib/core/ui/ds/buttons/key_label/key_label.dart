import 'package:material_ui/material_ui.dart';

import '../../tokens/ds_tokens.dart';

/// The label of a button with the key that does the same: «Створити (Ins)», as
/// `AppCommands.withKey` words it. What the button does is set as a label; the
/// key after it steps back, so a row of buttons is read by its words. A label
/// without a key is a plain text.
class KeyLabel extends StatelessWidget {
  const KeyLabel(this.text, {super.key});

  final String text;

  /// The names of the keys that stand alone in a label.
  static const _names = ['Enter', 'Esc', 'Ins', 'Del', 'Space', 'Пробіл'];

  /// The key at the end of a label, as `AppCommands.hint` names it: «(F7)»,
  /// «(Ctrl+Shift+F5)», on a Mac «(⌘S)», «(⌥=)». A number or a format in
  /// brackets («Файли (2)», «Імпорт (XML)») is not a key.
  static final _key = RegExp(
    r' \((?:'
    '(?:(?:Ctrl|Alt|Shift) ?\\+ ?|[⌘⌥⇧⌃]\\+?)*'
    '(?:Ctrl|Alt|Shift|${_names.join('|')}|F\\d{1,2}|[↑↓←→+\\-/])'
    '|(?:(?:Ctrl|Alt|Shift) ?\\+ ?|[⌘⌥⇧⌃]\\+?)+[A-ZА-ЯІЇЄҐ0-9=]'
    r')(?: ?/ ?[^)]+)?\)$',
  );

  @override
  Widget build(BuildContext context) {
    final at = _key.firstMatch(text)?.start;
    if (at == null) return Text(text);
    return Text.rich(
      TextSpan(
        text: text.substring(0, at),
        children: [
          TextSpan(
            text: text.substring(at),
            style: const TextStyle(
              fontSize: DsFontSize.caption,
              fontWeight: DsFontWeight.regular,
            ),
          ),
        ],
      ),
    );
  }
}
