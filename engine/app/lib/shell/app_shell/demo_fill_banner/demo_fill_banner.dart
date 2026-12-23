import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../../../features/bases/demo_fill.dart';

/// A banner across the top of the window while a database with bulk demo data
/// is being filled in the background ([demoFillProvider]): it shows the
/// progress, a bar of the months and «Зупинити». Work in the database continues
/// meanwhile. When the filling ends, the banner reports the outcome (complete,
/// stopped, failed) until «Закрити».
class DemoFillBanner extends ConsumerWidget {
  const DemoFillBanner({super.key});

  /// The banner appears and disappears smoothly ([DsAppear]).
  @override
  Widget build(BuildContext context, WidgetRef ref) =>
      DsAppear(child: _strip(ref));

  Widget? _strip(WidgetRef ref) {
    final fill = ref.watch(demoFillProvider);
    if (fill == null) return null;
    final controller = ref.read(demoFillProvider.notifier);
    final tone = fill.running
        ? StatusTone.info
        : fill.error == null && fill.seeding.complete
        ? StatusTone.success
        : StatusTone.warning;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        NoticeBanner(
          key: const Key('demo-fill-banner'),
          tone: tone,
          strip: true,
          icon: fill.running ? Icons.playlist_add : null,
          text: fill.text,
          actions: [
            if (fill.running)
              OutlinedButton(
                key: const Key('demo-fill-stop'),
                onPressed: fill.stopping
                    ? null
                    : () => unawaited(controller.stop()),
                child: const Text('Зупинити'),
              ),
          ],
          onClose: fill.running ? null : controller.dismiss,
          closeKey: const Key('demo-fill-close'),
        ),
        if (fill.running)
          LinearProgressIndicator(
            value: fill.seeding.fraction,
            minHeight: 2,
            semanticsLabel: 'Заповнення демо-даних',
          ),
      ],
    );
  }
}
