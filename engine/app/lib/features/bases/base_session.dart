import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/period.dart';
import '../../core/period_lock.dart';
import '../../core/providers.dart';
import '../../core/session.dart';
import '../../core/session_epoch.dart';
import '../../core/ui_prefs.dart';
import '../../shell/app_shell/shell_slots.dart';
import '../../shell/routes.dart';
import '../auth/auth_controller.dart';
import '../auth/auth_models.dart';
import '../sections/sections_provider.dart';
import '../settings/settings_api.dart';
import 'bases_api.dart';

/// Opens database [id] for this client by signing in to it
/// ([AuthController.enterBase]). The server has no «current base»: each call
/// uses the database of its token, so there is nothing to switch on the server.
/// [session] is the session that `infobase.create {firstUser}` returned.
/// Returns `false` when the login screen must be shown (`auth.user.list` of a
/// database without users reports `needsFirstUser`, and the login screen asks
/// for the first user).
Future<bool> openBase(WidgetRef ref, String id, {AuthSession? session}) {
  final auth = ref.read(authProvider.notifier);
  if (session != null) auth.adopt(session);
  return auth.enterBase(id);
}

/// «Вийти й обрати іншу базу» (databases are chosen on the login screen; the
/// program has no «Бази»): ends the session and shows the login screen on its
/// database list, with the one just left selected. The page the user was on is
/// not kept: another database starts from its Головна. The modules' steps
/// ([beforeLeaving]) run first.
Future<void> leaveToOtherBase(BuildContext context, WidgetRef ref) async {
  final router = GoRouter.of(context);
  final auth = ref.read(authProvider.notifier);
  final base = ref.read(clientBaseIdProvider);
  // Runs the modules' steps before leaving (the public demo's offer).
  await beforeLeaving(context, ref);
  await auth.logout();
  router.go(AppRoutes.loginPage(base: base, bases: true));
}

/// The first user of a database that the signed-in user creates: the creator,
/// without a password; `null` if there are no users.
FirstUserInput? creatorAsFirstUser(WidgetRef ref) {
  final user = ref.read(authProvider).user;
  if (user == null) return null;
  return FirstUserInput(name: user.name, position: user.position);
}

/// Drops every cached response for the previous database after the server
/// switched, created, reset or restored a database («Клієнт скидає всі кеші
/// метаданих і провайдери»). The build metadata does not belong to a database,
/// so it is kept, keyed by its `metaHash`.
///
/// Also starts a new epoch of the client state ([SessionEpoch.next]): the
/// responses kept for the session ([keepForSession]) and the calls and errors
/// that diagnostics remember (the modules' screen context, a bug report) belong
/// to the previous user or database.
void reloadClientState(WidgetRef ref) {
  ref.read(sessionEpochProvider.notifier).next();
  forgetLayoutPrefs(ref);
  // Drops the database metadata. The build model stays: if the new session has
  // a different `metaHash`, the model is read again with `ifNoneMatch`
  // (`followMetaHash`).
  invalidateBaseMetadata(ref);
  ref
    ..invalidate(organizationsProvider)
    ..invalidate(sectionsProvider)
    // This is a reload, not a refresh, so the menu of the previous user or
    // database is not shown while the new one loads (`menuShowsOf`).
    ..invalidate(menuAccessProvider, asReload: true)
    ..invalidate(serverPrefsProvider)
    ..invalidate(basesRegistryProvider)
    ..invalidate(demoTemplatesProvider)
    ..invalidate(normsProvider)
    ..invalidate(normVersionsProvider)
    ..invalidate(normOnDateProvider)
    ..invalidate(periodLockProvider)
    ..invalidate(policyProvider)
    ..invalidate(lockDateProvider);
}

/// Forgets the previous database's layout preferences (table sorting, dividers,
/// journal filters, one-time hints). They belong to that database (`ui.prefs`),
/// and the new one restores its own after [serverPrefsProvider] reloads.
/// Otherwise a sort chosen in the demo database would keep sorting the journal
/// and the pickers of a freshly created one: the values stay in
/// [layoutPrefsProvider] and the browser cache, and a database without its own
/// value falls back to them.
void forgetLayoutPrefs(WidgetRef ref) {
  final layout = ref.read(layoutPrefsProvider);
  final store = ref.read(keyValueStoreProvider);
  for (final key in layout.keys) {
    if (!UiPrefKeys.isLayoutKey(key)) continue;
    unawaited(store.remove('${LayoutPrefs.cachePrefix}$key'));
  }
  ref.invalidate(layoutPrefsProvider);
}

/// Sets the working period of a freshly opened database: the value stored in
/// the database wins, otherwise [hint] (the demo year's December or the month
/// accounting starts).
///
/// The period is set even if the requesting page is gone by then: it belongs to
/// the session, so its controller is read before the async gap.
Future<void> applyWorkingPeriod(WidgetRef ref, Period? hint) async {
  final working = ref.read(workingPeriodProvider.notifier);
  final prefs = await ref.read(serverPrefsProvider.future);
  final stored = Period.tryParse(prefs?[UiPrefKeys.workingPeriod]?.toString());
  final period = stored ?? hint;
  if (period == null) return;
  if (stored != null) {
    await working.restore(stored);
  } else {
    await working.set(period);
  }
}
