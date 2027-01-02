import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/ui/ds/ds.dart';
import '../../../../features/program_updates/updates_api.dart';
import '../about_dialog/about_dialog.dart';

/// The new-version mark in the header: shown while the server's update check
/// knows of a newer release (`server.updateCheck.get`, `NEWER`), even after
/// «Пізніше» in the startup notice, which only hides the strip. A click opens
/// «Про програму» with the version and its download link. Other builds show
/// nothing.
class UpdateMark extends ConsumerWidget {
  const UpdateMark({super.key, this.gap = 0});

  /// The room before the mark, which comes and goes with it.
  final double gap;

  /// The mark's tooltip for [version].
  static String tooltipOf(String version) =>
      'Вийшла нова версія $version: докладно в «Про програму»';

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final newer = ref.watch(updateCheckProvider).value?.newer;
    if (newer == null) return const SizedBox.shrink();
    return Padding(
      padding: EdgeInsetsDirectional.only(start: gap),
      child: ToolbarIconButton(
        key: const Key('update-mark'),
        tooltip: tooltipOf(newer.version),
        icon: DsIcons.newRelease,
        onPressed: () => unawaited(showAboutProgramDialog(context)),
      ),
    );
  }
}
