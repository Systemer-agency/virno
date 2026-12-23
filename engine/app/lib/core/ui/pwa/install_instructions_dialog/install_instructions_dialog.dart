/// «Встановити застосунок» on an iPhone and an iPad: Safari has no install
/// prompt (`beforeinstallprompt`), so the program is added to the home screen
/// by hand.
library;

import 'package:material_ui/material_ui.dart';

import '../../app_dialog/app_dialog.dart';
import '../../ds/ds.dart';

/// Opens [InstallInstructionsDialog].
Future<void> showInstallInstructions(BuildContext context) =>
    showAppDialog<void>(
      context,
      builder: (_) => const InstallInstructionsDialog(),
    );

/// The steps «Поділитися → На початковий екран → Додати», with the picture
/// of the button «Поділитися» as Safari draws it.
class InstallInstructionsDialog extends StatelessWidget {
  const InstallInstructionsDialog({super.key});

  /// The steps, in order.
  static const steps = [
    'Натисніть «Поділитися» на панелі Safari. На iPhone з iOS 26 воно '
        'в меню «⋯» поруч з адресою.',
    'Оберіть «На початковий екран». Якщо пункту не видно, прокрутіть '
        'список донизу.',
    'Натисніть «Додати».',
  ];

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return AppDialog(
      key: const Key('install-instructions'),
      title: 'Встановити застосунок',
      size: DialogSize.small,
      dismiss: DialogDismiss.close,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text('На iPhone і iPad програму додають на початковий екран:'),
          const SizedBox(height: DsSpace.md),
          for (final (i, step) in steps.indexed) ...[
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                SizedBox(
                  width: DsSize.iconMd + DsSpace.md,
                  child: Text('${i + 1}.', style: DsText.strong(context)),
                ),
                Expanded(child: Text(step)),
                if (i == 0) ...[
                  const SizedBox(width: DsSpace.md),
                  Icon(
                    Icons.ios_share,
                    key: const Key('install-instructions-share'),
                    color: scheme.primary,
                    semanticLabel: 'Поділитися',
                  ),
                ],
              ],
            ),
            const SizedBox(height: DsSpace.sm),
          ],
          const SizedBox(height: DsSpace.sm),
          const Text(
            'Програма з\'явиться на початковому екрані як chekchek і '
            'відкриватиметься у власному вікні, без адресного рядка.',
          ),
        ],
      ),
    );
  }
}
