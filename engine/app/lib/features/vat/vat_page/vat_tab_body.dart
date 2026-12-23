import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/form_grid/form_body.dart';

/// The window of a phone, held upright or landscape: its shorter side is
/// narrower than [DsBreakpoint.phone].
bool vatPhoneWindow(BuildContext context) =>
    DsBreakpoint.isPhone(MediaQuery.sizeOf(context).shortestSide);

/// A tab of «ПДВ»: [head] (buttons, filters, notes) above [table], which takes
/// the rest of the tab.
///
/// In a phone window ([vatPhoneWindow]) the head and the table scroll as one
/// ([FormBody]): on a phone held in landscape the head alone is about as tall
/// as the tab, so the table keeps at least [DsForm.tableMinHeight] and the head
/// scrolls away above it. Elsewhere it is a column.
Widget vatHeadOverTable(
  BuildContext context, {
  required List<Widget> head,
  required Widget table,
}) {
  if (vatPhoneWindow(context)) {
    return FormBody(
      fields: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: head,
      ),
      rest: table,
      restMinHeight: DsForm.tableMinHeight,
    );
  }
  return Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      ...head,
      Expanded(child: table),
    ],
  );
}
