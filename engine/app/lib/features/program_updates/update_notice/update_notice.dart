import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/url_opener.dart';
import '../updates_api.dart';

/// The new-version notice at program start: a strip across the top of the
/// window, over the login, «Перший запуск», the list of databases and the
/// program alike, shown when the server's check found a newer release
/// ([UpdateCheck.notifies]). It is not a dialog, so work goes on beneath it.
///
/// «Що нового й завантажити» opens the release page; «Пізніше» hides the strip
/// until the program next starts (`server.updateCheck.set {postpone}`). A
/// version before 1.0 changes the data format, so the reminder returns once per
/// start instead of never again for that version, and a newer release is
/// announced immediately. The header mark and the line in «Про програму»
/// remain.
class UpdateNotice extends ConsumerWidget {
  const UpdateNotice({super.key});

  /// The text of the update strip for [version]. It promises nothing about the
  /// databases: before 1.0 a version may require a new one, and only the
  /// release page says so.
  static String textOf(String version) =>
      'Вийшла нова версія chekchek $version. Спершу прочитайте «Що нового»: '
      'там сказано, чи потрібна нова база. Перед оновленням зробіть копію '
      'теки даних.';

  Future<void> _open(BuildContext context, WidgetRef ref, String url) async {
    final ok = await ref.read(urlOpenerProvider)(url);
    if (!ok && context.mounted) {
      showErrorSnack(
        context,
        UserError('Не вдалося відкрити посилання $url. Скопіюйте його вручну.'),
      );
    }
  }

  Future<void> _later(BuildContext context, WidgetRef ref, String v) async {
    try {
      await ref.read(programUpdatesApiProvider).postpone(v);
    } on Object catch (e) {
      if (context.mounted) showErrorSnack(context, e);
      return;
    }
    if (context.mounted) ref.invalidate(updateCheckProvider);
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) =>
      DsAppear(child: _strip(context, ref));

  Widget? _strip(BuildContext context, WidgetRef ref) {
    final check = ref.watch(updateCheckProvider).value;
    final newer = check?.newer;
    if (check == null || newer == null || !check.notifies) return null;
    // Above the navigator (`OblikApp.builder`): the buttons need a material.
    return Material(
      type: MaterialType.transparency,
      child: _banner(context, ref, newer),
    );
  }

  Widget _banner(BuildContext context, WidgetRef ref, ProgramRelease newer) {
    return NoticeBanner(
      key: const Key('update-notice'),
      tone: StatusTone.info,
      strip: true,
      icon: Icons.new_releases_outlined,
      text: textOf(newer.version),
      actions: [
        withSemanticsId(
          'action:update-notice-open',
          FilledButton.tonal(
            key: const Key('update-notice-open'),
            onPressed: () => unawaited(_open(context, ref, newer.url)),
            child: const Text('Що нового й завантажити'),
          ),
        ),
        withSemanticsId(
          'action:update-notice-later',
          TextButton(
            key: const Key('update-notice-later'),
            onPressed: () => unawaited(_later(context, ref, newer.version)),
            child: const Text('Пізніше'),
          ),
        ),
      ],
    );
  }
}
