import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/client_update.dart';
import '../../../core/ui/ds/ds.dart';

/// A banner across the top of the window when the server now serves a new
/// version of the client ([clientUpdateProvider]) while the client still runs
/// the old one.
///
/// One text per action (the interface is the same in a browser tab, in the
/// window of an installed web app and in the desktop build). The web client, in
/// a tab or as an installed web app, reloads itself with «Оновити програму»
/// (not the «Оновити» of a list, Ctrl+Shift+F5, which is a different action),
/// so no browser button is needed. The desktop build says that the program has
/// to be updated ([ClientUpdateKind]).
class ClientUpdateBanner extends ConsumerWidget {
  const ClientUpdateBanner({super.key});

  /// The web client's text: «Оновити програму» reloads it.
  static const reloadText =
      'Сервер уже віддає нову версію програми, а тут відкрито стару. '
      'Збережіть відкриті документи й натисніть «Оновити програму».';

  /// The desktop build's text: the program itself must be updated.
  static const installText =
      'Сервер уже віддає нову версію програми, а на цьому комп\'ютері '
      'запущено стару. Збережіть відкриті документи, закрийте програму й '
      'запустіть нову версію (встановіть її, якщо ще не встановлено).';

  /// The banner appears and disappears smoothly ([DsAppear]): the top bar and
  /// the page under it move down and up instead of jumping.
  @override
  Widget build(BuildContext context, WidgetRef ref) =>
      DsAppear(child: _strip(ref));

  Widget? _strip(WidgetRef ref) {
    if (!ref.watch(clientUpdateProvider)) return null;
    final reload =
        ref.watch(clientUpdateKindProvider) == ClientUpdateKind.reload;
    return NoticeBanner(
      key: const Key('client-update-banner'),
      tone: StatusTone.warning,
      strip: true,
      icon: Icons.system_update_alt,
      text: reload ? reloadText : installText,
      actions: [
        if (reload)
          FilledButton.tonal(
            key: const Key('client-update-reload'),
            onPressed: ref.read(pageReloaderProvider),
            child: const Text('Оновити програму'),
          ),
      ],
    );
  }
}
