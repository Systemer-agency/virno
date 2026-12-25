import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../../../features/auth/user_chip.dart';
import '../top_bar/bar_parts.dart';

/// The top of the side panel of a wide window, under the logo: whose books they
/// are (the organization and its database), which month is open, and the search.
/// What the whole program works with stands in one place, over the sections.
class SidePanelHead extends StatelessWidget {
  const SidePanelHead({super.key, required this.onOpenPalette});

  final VoidCallback onOpenPalette;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(DsSpace.lg, 0, DsSpace.lg, DsSpace.md),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          DsButtonStyle.onNav(
            atStart: true,
            child: const OrganizationSelector(onPanel: true),
          ),
          const BaseButton(onPanel: true),
          const SizedBox(height: DsSpace.md),
          const PeriodSelector(onPanel: true),
          const SizedBox(height: DsSpace.sm),
          SearchButton(onPressed: onOpenPalette, onPanel: true),
        ],
      ),
    );
  }
}

/// The bottom of the side panel of a wide window: who works here and the link
/// with the server; above them, while a call waits for the database, the words
/// about it.
class SidePanelFoot extends StatelessWidget {
  const SidePanelFoot({super.key});

  static const double height = 48;

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        const WaitingNotice(onPanel: true),
        Container(
          height: height,
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.lg),
          decoration: BoxDecoration(
            border: Border(top: BorderSide(color: colors.navDivider)),
          ),
          child: const Row(
            children: [
              Expanded(child: UserChip()),
              SizedBox(width: DsSpace.md),
              LiveStatusIndicator(),
            ],
          ),
        ),
      ],
    );
  }
}
