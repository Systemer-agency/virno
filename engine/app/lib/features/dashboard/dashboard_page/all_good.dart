import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';

/// «✓ Усі документи періоду проведено»: a panel of the dashboard with nothing
/// left to do.
class DashboardAllGood extends StatelessWidget {
  const DashboardAllGood({super.key, required this.text});

  final String text;

  @override
  Widget build(BuildContext context) => Row(
    children: [
      const CheckMark(size: DsSize.iconLg),
      const SizedBox(width: DsSpace.lg),
      Expanded(child: Text(text)),
    ],
  );
}
