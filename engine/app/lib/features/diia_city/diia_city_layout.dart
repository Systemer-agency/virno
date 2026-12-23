import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../core/ui/ds/ds.dart';

/// [head] (notes), [table] and, under the table, [details] (the selected row,
/// the deadlines): the table takes the rest of the page.
///
/// In a phone-sized window, portrait or landscape (its shorter side is narrower
/// than [DsBreakpoint.phone]), they scroll as one: the table keeps the page
/// height less a strip ([DsSize.tab]) for the finger to scroll by, but at least
/// [DsForm.tableMinHeight], and the details follow it. Otherwise, in landscape
/// the details would leave the table no rows.
Widget diiaTableOverDetails({
  required BuildContext context,
  List<Widget> head = const [],
  required Widget table,
  required Widget details,
}) {
  if (!DsBreakpoint.isPhone(MediaQuery.sizeOf(context).shortestSide)) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ...head,
        Expanded(child: table),
        details,
      ],
    );
  }
  return LayoutBuilder(
    builder: (context, box) => SingleChildScrollView(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ...head,
          SizedBox(
            height: math.max(DsForm.tableMinHeight, box.maxHeight - DsSize.tab),
            child: table,
          ),
          details,
        ],
      ),
    ),
  );
}
