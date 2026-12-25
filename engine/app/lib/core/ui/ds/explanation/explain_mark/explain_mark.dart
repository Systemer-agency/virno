// The key goes to the Material button this component builds, so tests find that
// widget by `Key(…)` (see `../../buttons/button_style.dart`).
// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'package:material_ui/material_ui.dart';

import '../../../actions/app_commands.dart';
import '../../icons/ds_icons.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_tokens.dart';
import '../../trace/trace_style.dart';

/// Marks a number that has an explanation: a small corner in the top right of
/// its cell or field, like the note marker in a spreadsheet («Пояснення
/// розрахунку»). The mark is there only where the server says so
/// (`fieldStates.explained`); it takes no clicks and has no semantics
/// identifier, so a harness reads it as a state of the cell.
class ExplainMark extends StatelessWidget {
  const ExplainMark({super.key, required this.child, this.marked = true});

  /// The content of the cell or the field.
  final Widget child;

  /// If `false`, just [child] (the tree keeps its shape when the mark appears
  /// and disappears).
  final bool marked;

  @override
  Widget build(BuildContext context) => Stack(
    fit: StackFit.passthrough,
    children: [
      child,
      if (marked)
        Positioned(
          top: 0,
          right: 0,
          child: IgnorePointer(
            child: CustomPaint(
              size: const Size.square(DsTrace.mark),
              painter: _CornerPainter(Theme.of(context).colorScheme.primary),
            ),
          ),
        ),
    ],
  );
}

class _CornerPainter extends CustomPainter {
  const _CornerPainter(this.color);

  final Color color;

  @override
  void paint(Canvas canvas, Size size) => canvas.drawPath(
    Path()
      ..moveTo(0, 0)
      ..lineTo(size.width, 0)
      ..lineTo(size.width, size.height)
      ..close(),
    Paint()..color = color,
  );

  @override
  bool shouldRepaint(_CornerPainter old) => old.color != color;
}

/// The «?» button: «Пояснення розрахунку» of the current cell or of a field. It
/// is a mouse helper (Shift+F1 does the same), so Tab and Enter never stop on
/// it.
///
/// [ExplainButton.cell] is the button at the edge of the current cell of a
/// grid, of a row in the postings panel or of a report cell, one of each on the
/// screen, `action:<id>` (`action:explain` of the table part,
/// `action:explain-entry` of the postings). [ExplainButton.field] is the button
/// inside a header field or a total, `action:explain-<field>`.
class ExplainButton extends StatelessWidget {
  /// The button of the current cell: as small as the picker button of a
  /// cell (`DsGridCellButton`). [id] names it in the semantics tree,
  /// `action:<id>`: one per grid on the screen.
  const ExplainButton.cell({
    Key? key,
    required this.onPressed,
    String this.id = 'explain',
  }) : _key = key,
       field = null;

  /// The button inside the field [field]: the size of a field button
  /// (`DsFieldButton`).
  const ExplainButton.field({
    Key? key,
    required String this.field,
    required this.onPressed,
  }) : _key = key,
       id = null;

  final Key? _key;

  /// The semantics name of a cell button (`explain`, `explain-entry`).
  final String? id;

  /// The name of the field that the button belongs to; `null` for the current
  /// cell.
  final String? field;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    final inField = field != null;
    final side = inField ? DsSize.fieldButton : DsSize.iconSm + DsSpace.xs;
    return withSemanticsId(
      inField ? 'action:explain-$field' : 'action:${id ?? 'explain'}',
      ExcludeFocus(
        child: IconButton(
          key: _key,
          tooltip: AppCommands.withKey(
            context,
            ExplainLabel.of(context),
            AppCommands.explain,
          ),
          onPressed: onPressed,
          icon: const Icon(DsIcons.question),
          iconSize: inField ? DsSize.fieldIcon : DsSize.iconSm,
          padding: EdgeInsets.zero,
          visualDensity: inField
              ? VisualDensity.standard
              : VisualDensity.compact,
          style: IconButton.styleFrom(
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
          ),
          constraints: BoxConstraints.tightFor(width: side, height: side),
        ),
      ),
    );
  }
}

/// The name of the command that «?» runs (its key, Shift+F1, is added for mouse
/// users). It is provided to the buttons below by whoever offers the
/// explanations, that is, by the module that opens them: the program has no
/// name for a command it does not have.
class ExplainLabel extends InheritedWidget {
  const ExplainLabel({super.key, required this.label, required super.child});

  final String label;

  /// The name provided above [context]; empty if none was provided.
  static String of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<ExplainLabel>()?.label ?? '';

  @override
  bool updateShouldNotify(ExplainLabel oldWidget) => oldWidget.label != label;
}
