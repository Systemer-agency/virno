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

/// Who works here, at the top of the `⋮` menu of the bar: the name, «Змінити
/// пароль…», «Хто працює», «Журнал моїх змін» and «Вийти». «Вийти» is under the
/// sections of the side menu too.
abstract final class UserMenu {
  /// The items, the name on top.
  static List<PopupMenuEntry<String>> items(SessionUser user) => [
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
      key: Key('user-menu-logout'),
      value: 'user.logout',
      child: Text('Вийти'),
    ),
    const PopupMenuDivider(),
  ];

  /// Runs the item [value]; returns `false` if it is not one of them.
  static bool handle(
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
}
