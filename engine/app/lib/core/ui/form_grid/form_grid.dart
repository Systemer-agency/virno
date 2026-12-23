import 'package:material_ui/material_ui.dart';

import '../ds/ds.dart';
import 'form_body.dart';
import 'form_layout_policy.dart';

export 'form_body.dart';
export 'form_layout_policy.dart';

/// The fields of a generic form (document header, catalog card) on the
/// responsive grid of [FormLayoutPolicy]: groups of fields in one to four
/// columns, every field a whole number of tracks wide ([DsForm], «Сітка
/// форми»).
///
/// The widget only places the editors it is given; their keys, focus and values
/// belong to the caller. Traversal follows the visual order: a group row by
/// row, the groups of a column top to bottom, the columns left to right.
class FormGrid extends StatefulWidget {
  const FormGrid({super.key, required this.groups});

  /// The groups in the order of traversal ([FormLayoutPolicy.groups]).
  final List<FormGridGroup> groups;

  /// Key of the title of a group: `form-group:<title>`.
  static Key groupKey(String title) => ValueKey('form-group:$title');

  @override
  State<FormGrid> createState() => FormGridState();
}

class FormGridState extends State<FormGrid> {
  /// A field keeps its state (the text being typed, the focus) when the
  /// grid moves it to another row or column: the window was resized, a
  /// field above it appeared.
  final _cells = <String, GlobalKey>{};

  /// Measured widths of labels: a label is measured once per text.
  final _labels = <(String, bool), double>{};

  /// The plan of the last build (for tests and harnesses).
  FormPlan? plan;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // The theme or the text scale may have changed: measure anew.
    _labels.clear();
  }

  /// The width of a label as the form draws it: the floating label of a field
  /// uses the theme's label style scaled down as Material floats it
  /// ([DsForm.floatingLabelScale]); a checkbox uses the text of a field.
  double _labelWidth(String label, {required bool checkbox}) =>
      _labels.putIfAbsent((label, checkbox), () {
        final text = DsFieldStyle.textOf(context);
        final style = checkbox
            ? text
            : text
                  .merge(
                    WidgetStateProperty.resolveAs(
                      Theme.of(context).inputDecorationTheme.labelStyle,
                      const <WidgetState>{},
                    ),
                  )
                  .copyWith(height: 1);
        final painter = TextPainter(
          text: TextSpan(text: label, style: style),
          textDirection: Directionality.of(context),
          textScaler: MediaQuery.textScalerOf(context),
          maxLines: 1,
        )..layout();
        final width = painter.width;
        painter.dispose();
        return checkbox ? width : width * DsForm.floatingLabelScale;
      });

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final plan = this.plan = FormLayoutPolicy.plan(
        widget.groups,
        constraints.maxWidth,
        label: _labelWidth,
      );
      return Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final (i, column) in plan.columns.indexed) ...[
            if (i > 0) const SizedBox(width: DsForm.columnGap),
            SizedBox(
              width: plan.columnWidth,
              // A column is traversed whole before the next one.
              child: FocusTraversalGroup(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final (j, group) in column.indexed) ...[
                      if (j > 0) const SizedBox(height: DsForm.groupGap),
                      ..._group(plan, group),
                    ],
                  ],
                ),
              ),
            ),
          ],
        ],
      );
    },
  );

  /// The title of [group] and its rows, each a [FormUnit], with the title in
  /// the unit of the first row: a scrolling pane of fields ends under a whole
  /// row, never under a title alone ([FormBody]).
  List<Widget> _group(FormPlan plan, FormGroupPlan group) {
    final title = group.title == null
        ? null
        : SizedBox(
            height: DsForm.groupTitle,
            child: Align(
              alignment: Alignment.topLeft,
              child: _GroupTitle(
                group.title!,
                maxWidth: plan.columnWidth - DsSpace.xxl - DsSpace.md,
              ),
            ),
          );
    return [
      if (group.rows.isEmpty && title != null) FormUnit(child: title),
      for (final (i, row) in group.rows.indexed) ...[
        if (i > 0)
          SizedBox(height: FormLayoutPolicy.rowGap(group.rows[i - 1], row)),
        FormUnit(
          child: i == 0 && title != null
              ? Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [title, _row(plan, row)],
                )
              : _row(plan, row),
        ),
      ],
    ];
  }

  Widget _row(FormPlan plan, List<FormCell> row) => Row(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      for (final (k, cell) in row.indexed) ...[
        if (k > 0) const SizedBox(width: DsForm.gap),
        SizedBox(
          width: plan.widthOf(cell.tracks),
          child: KeyedSubtree(
            key: _cells.putIfAbsent(cell.field.name, GlobalKey.new),
            child: cell.field.child,
          ),
        ),
      ],
    ],
  );
}

/// The title of a group and a rule to the edge of its column.
class _GroupTitle extends StatelessWidget {
  const _GroupTitle(this.title, {required this.maxWidth});

  final String title;

  /// Most width of the title: a rule is left after it.
  final double maxWidth;

  @override
  Widget build(BuildContext context) => Row(
    children: [
      // The title takes what it needs, and the rule takes the rest of the
      // column.
      ConstrainedBox(
        constraints: BoxConstraints(maxWidth: maxWidth),
        child: Text(
          title,
          key: FormGrid.groupKey(title),
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: DsText.captionMuted(context).strong,
        ),
      ),
      const SizedBox(width: DsSpace.md),
      const Expanded(child: Divider(height: 1)),
    ],
  );
}
