import 'package:material_ui/material_ui.dart';

import '../../semantics_id.dart';
import '../../tokens/ds_tokens.dart';

/// One label / value pair of a [KeyValueList].
class KeyValue {
  const KeyValue(
    this.label,
    this.value, {
    this.key,
    this.color,
    this.emphasis = false,
    this.sign,
    this.id,
  });

  /// The name of the pair in the semantics tree. The pair is
  /// `status:<list>.<id>` in a list with a [KeyValueList.semanticsId]
  /// (`status:<id>` without one), a node that reports the label and the value.
  /// `null` means no identifier.
  final String? id;

  final String label;

  /// Shown as «—» when empty.
  final String value;

  /// Key of the value text (tests find the value by it).
  final Key? key;

  /// Colour of the value (a warning, an error).
  final Color? color;

  /// The result line of a calculation, a total.
  final bool emphasis;

  /// Leading «+», «−», «=» of a calculation (the balance of СЕА ПДВ).
  final String? sign;
}

/// How a [KeyValueList] lays its pairs out.
enum KeyValueLayout {
  /// One pair per line: labels in a column, values after them.
  lines,

  /// Pairs side by side, wrapping: the label small above its value (the
  /// header of a document snapshot, the balances of an asset).
  wrap,
}

/// Label / value pairs: the overview of an organization, the summary of a
/// setup, the result of a registration, the header of a document snapshot.
///
/// In [KeyValueLayout.lines] the labels take the width of the longest one, at
/// most [maxLabelShare] of the line (or a fixed [labelWidth]); with [numeric]
/// the values are amounts, right-aligned at the end of the line.
class KeyValueList extends StatelessWidget {
  const KeyValueList({
    super.key,
    required this.items,
    this.layout = KeyValueLayout.lines,
    this.labelWidth,
    this.numeric = false,
    this.semanticsId,
  });

  /// The name of the list in the semantics tree: the list is
  /// `status:<semanticsId>`, and a pair with a [KeyValue.id] is
  /// `status:<semanticsId>.<id>`. If `null`, the list has no separate node.
  final String? semanticsId;

  /// Share of the width the label column may take at most; a longer label
  /// wraps, so the values keep room.
  static const double maxLabelShare = 0.45;

  final List<KeyValue> items;
  final KeyValueLayout layout;
  final double? labelWidth;
  final bool numeric;

  String? _idOf(KeyValue item) => figureIdOf(semanticsId, item.id);

  @override
  Widget build(BuildContext context) =>
      figureGroup(semanticsId, _pairs(context));

  Widget _pairs(BuildContext context) {
    if (layout == KeyValueLayout.wrap) {
      return Wrap(
        spacing: DsSpace.xxl,
        runSpacing: DsSpace.md,
        children: [
          for (final i in items) _StackedPair(item: i, semanticsId: _idOf(i)),
        ],
      );
    }
    final fixed = labelWidth;
    if (fixed != null || numeric) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          for (final i in items)
            KeyValueLine(
              label: i.label,
              value: i.value,
              valueKey: i.key,
              valueColor: i.color,
              emphasis: i.emphasis,
              sign: i.sign,
              numeric: numeric,
              labelWidth: fixed ?? KeyValueLine.defaultLabelWidth,
              semanticsId: _idOf(i),
            ),
        ],
      );
    }
    return Table(
      columnWidths: const {
        0: MinColumnWidth(
          IntrinsicColumnWidth(),
          FractionColumnWidth(maxLabelShare),
        ),
        1: FlexColumnWidth(),
      },
      children: [
        for (final i in items)
          TableRow(
            children: [
              Padding(
                padding: const EdgeInsets.only(
                  top: DsSpace.xxs,
                  bottom: DsSpace.xxs,
                  right: DsSpace.xl,
                ),
                child: figureCaption(
                  _idOf(i),
                  Text(i.label, style: KeyValueLine._labelStyle(context)),
                ),
              ),
              Padding(
                padding: const EdgeInsets.symmetric(vertical: DsSpace.xxs),
                child: figureNode(
                  _idOf(i),
                  i.label,
                  Text(
                    i.value.isEmpty ? '—' : i.value,
                    key: i.key,
                    style: KeyValueLine._valueStyle(i.color, i.emphasis),
                  ),
                ),
              ),
            ],
          ),
      ],
    );
  }
}

/// A single label / value line, for a pair placed among other widgets (a
/// dashboard panel line wrapped in a link, a conditionally shown line). The
/// value is the text [value] or, for links inside the value, [valueChild].
class KeyValueLine extends StatelessWidget {
  const KeyValueLine({
    super.key,
    required this.label,
    this.value = '',
    this.valueChild,
    this.valueKey,
    this.valueColor,
    this.emphasis = false,
    this.numeric = false,
    this.sign,
    this.labelWidth = defaultLabelWidth,
    this.semanticsId,
  });

  /// The full semantics identifier of the line (`status:org.code`), on one node
  /// that reports the label and the value; `null` for none.
  final String? semanticsId;

  /// Label column of overview panels.
  static const double defaultLabelWidth = 170;

  final String label;
  final String value;
  final Widget? valueChild;
  final Key? valueKey;
  final Color? valueColor;
  final bool emphasis;

  /// Whether the value is an amount: the label takes the line and the value
  /// sits at its end.
  final bool numeric;
  final String? sign;
  final double labelWidth;

  static TextStyle _labelStyle(BuildContext context) =>
      TextStyle(color: Theme.of(context).colorScheme.onSurfaceVariant);

  /// Values are often amounts and dates: tabular figures keep them in
  /// columns (letters are not affected).
  static TextStyle _valueStyle(Color? color, bool emphasis) => TextStyle(
    color: color,
    fontWeight: emphasis ? DsFontWeight.heading : DsFontWeight.regular,
    fontFeatures: const [FontFeature.tabularFigures()],
  );

  @override
  Widget build(BuildContext context) {
    final valueStyle = _valueStyle(valueColor, emphasis);
    final valueWidget =
        valueChild ??
        Text(
          value.isEmpty && !numeric ? '—' : value,
          key: valueKey,
          textAlign: numeric ? TextAlign.right : TextAlign.left,
          style: valueStyle,
        );
    final labelStyle = emphasis
        ? _labelStyle(context).copyWith(fontWeight: DsFontWeight.heading)
        : _labelStyle(context);
    final id = semanticsId;
    final labelWidget = figureCaption(id, Text(label, style: labelStyle));
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: DsSpace.xxs),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (sign case final s?)
            SizedBox(
              width: DsSpace.xl + DsSpace.xs,
              child: Text(s, style: valueStyle),
            ),
          if (numeric) ...[
            Expanded(child: labelWidget),
            const SizedBox(width: DsSpace.md),
            figureNode(id, label, valueWidget),
          ] else ...[
            SizedBox(
              width: labelWidth,
              child: Padding(
                padding: const EdgeInsets.only(right: DsSpace.md),
                child: labelWidget,
              ),
            ),
            Expanded(child: figureNode(id, label, valueWidget)),
          ],
        ],
      ),
    );
  }
}

class _StackedPair extends StatelessWidget {
  const _StackedPair({required this.item, this.semanticsId});

  final KeyValue item;
  final String? semanticsId;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    mainAxisSize: MainAxisSize.min,
    children: [
      figureCaption(
        semanticsId,
        Text(item.label, style: Theme.of(context).textTheme.bodySmall),
      ),
      figureNode(
        semanticsId,
        item.label,
        Text(
          item.value.isEmpty ? '—' : item.value,
          key: item.key,
          style: TextStyle(
            color: item.color,
            fontWeight: item.emphasis ? DsFontWeight.heading : null,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
      ),
    ],
  );
}
