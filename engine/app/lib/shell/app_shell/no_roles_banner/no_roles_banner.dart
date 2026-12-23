import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../../../features/users/access_api.dart';

/// A banner across the top of the window for a user who has no role in this
/// database («Користувач без жодної ролі»): the menu keeps only what everyone
/// has, and the program explains why once instead of refusing on every screen.
/// It disappears by itself when the administrator assigns a role (an `access`
/// row of the change feed).
class NoRolesBanner extends ConsumerWidget {
  const NoRolesBanner({super.key});

  /// The banner text.
  static const text =
      'Вам ще не надано прав у цій базі. Зверніться до адміністратора '
      'бази: він призначить вам роль у «Адміністрування → Користувачі».';

  /// The banner appears and disappears smoothly ([DsAppear]): a role assigned
  /// meanwhile folds it away.
  @override
  Widget build(BuildContext context, WidgetRef ref) => DsAppear(
    child: ref.watch(hasNoRolesProvider)
        ? const NoticeBanner(
            key: Key('no-roles-banner'),
            tone: StatusTone.warning,
            strip: true,
            icon: Icons.lock_outline,
            text: text,
          )
        : null,
  );
}
