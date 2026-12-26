import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/ui/app_dialog/app_dialog.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/unload_guard.dart';
import '../../shell/app_shell/shell_slots.dart';
import '../../shell/routes.dart';
import 'auth_controller.dart';
import 'auth_models.dart';
import 'password_dialog/password_dialog.dart';

/// «Олег Петренко» at the foot of the side panel, with «Змінити пароль…», «Хто
/// працює», «Журнал моїх змін» and «Вийти». Shows nothing without a session (a
/// server without users). A window without the panel has the same items at the
/// top of the `⋮` menu ([userMenuItems]).
class UserChip extends ConsumerWidget {
  const UserChip({super.key});

  /// The items of the user menu; [header] adds the name on top (the menu
  /// `⋮` of a window without the side panel).
  static List<PopupMenuEntry<String>> userMenuItems(
    SessionUser user, {
    bool header = false,
  }) => [
    if (header)
      PopupMenuItem<String>(
        key: const Key('user-menu-header'),
        enabled: false,
        child: Text('Користувач: ${user.name}'),
      ),
    PopupMenuItem(
      value: 'user.password',
      child: Text(user.hasPassword ? 'Змінити пароль…' : 'Задати пароль…'),
    ),
    const PopupMenuItem(value: 'user.sessions', child: Text('Хто працює')),
    const PopupMenuItem(value: 'user.journal', child: Text('Журнал моїх змін')),
    const PopupMenuItem(
      key: Key('user-chip-logout'),
      value: 'user.logout',
      child: Text('Вийти'),
    ),
    if (header) const PopupMenuDivider(),
  ];

  /// Runs the user menu item [value]; returns `false` if it is not a user item.
  static bool handleUserMenu(
    BuildContext context,
    WidgetRef ref,
    String value,
  ) {
    final user = ref.read(authProvider).user;
    if (user == null || !value.startsWith('user.')) return false;
    switch (value) {
      case 'user.password':
        unawaited(_password(context, ref, user));
      case 'user.sessions':
        context.go(AppRoutes.users(sessions: true));
      case 'user.journal':
        context.go(AppRoutes.auditJournal(user: user.id));
      case 'user.logout':
        unawaited(logout(context, ref));
    }
    return true;
  }

  /// «Вийти»: the open forms ask about their unsaved changes first
  /// ([LeaveGuards.askAll]), then come the steps of the modules
  /// ([beforeLeaving]), then the session ends.
  static Future<void> logout(BuildContext context, WidgetRef ref) async {
    final auth = ref.read(authProvider.notifier);
    if (!await LeaveGuards.askAll()) return;
    if (!context.mounted) return;
    await beforeLeaving(context, ref);
    await auth.logout();
  }

  static Future<void> _password(
    BuildContext context,
    WidgetRef ref,
    SessionUser user,
  ) async {
    final changed = await showAppDialog<PasswordOutcome>(
      context,
      builder: (_) => PasswordDialog(
        userId: user.id,
        userName: user.name,
        hasPassword: user.hasPassword,
        self: true,
      ),
    );
    if (changed == PasswordOutcome.changed && context.mounted) {
      showSnack(context, 'Пароль змінено');
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final user = ref.watch(currentUserProvider);
    if (user == null) return const SizedBox.shrink();
    final colors = DsColors.of(context);
    return PopupMenuButton<String>(
      key: const Key('user-chip'),
      tooltip: 'Користувач: ${user.name}',
      onSelected: (v) => handleUserMenu(context, ref, v),
      // The keyboard walks the menu opened by a click too.
      itemBuilder: (_) => [ArrowMenu(entries: userMenuItems(user))],
      borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: DsSpace.xs),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            _Initials(user.name),
            const SizedBox(width: DsSpace.md),
            Flexible(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 160),
                child: Text(
                  user.name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: colors.navForeground),
                ),
              ),
            ),
            const SizedBox(width: DsSpace.xxs),
            Icon(
              DsIcons.chevronUp,
              size: DsSize.iconSm,
              color: colors.navMuted,
            ),
          ],
        ),
      ),
    );
  }
}

/// The initials of the user on a small square («ОП»), read aloud by nobody: the
/// name stands beside them.
class _Initials extends StatelessWidget {
  const _Initials(this.name);

  final String name;

  /// The first letters of the first two words of [name].
  static String of(String name) => [
    for (final word in name.trim().split(RegExp(r'\s+')).take(2))
      if (word.isNotEmpty) word.characters.first.toUpperCase(),
  ].join();

  @override
  Widget build(BuildContext context) {
    final colors = DsColors.of(context);
    return ExcludeSemantics(
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: colors.navField,
          borderRadius: BorderRadius.circular(DsShape.of(context).radiusMark),
        ),
        child: SizedBox.square(
          dimension: DsSize.fieldButton,
          child: Center(
            child: Text(
              of(name),
              maxLines: 1,
              textScaler: TextScaler.noScaling,
              style: DsText.badge(context)
                  .copyWith(color: colors.navForeground),
            ),
          ),
        ),
      ),
    );
  }
}
