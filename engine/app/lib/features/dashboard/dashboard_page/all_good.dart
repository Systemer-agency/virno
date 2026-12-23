import 'package:material_ui/material_ui.dart';

import '../../../core/theme/app_theme.dart';

class DashboardAllGood extends StatelessWidget {
  const DashboardAllGood({super.key, required this.text});

  final String text;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 8),
      child: Row(
        children: [
          Icon(Icons.check_circle_outline, color: scheme.posted, size: 18),
          const SizedBox(width: 8),
          Expanded(child: Text(text)),
        ],
      ),
    );
  }
}
