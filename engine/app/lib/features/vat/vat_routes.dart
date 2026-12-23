import 'package:go_router/go_router.dart';

import '../../core/ui/unload_guard.dart';

import 'package:material_ui/material_ui.dart';

import 'vat_page/vat_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// The routes of the «ПДВ» pages.
abstract final class VatRoutes {
  static const root = '/vat';
}

/// `/vat?tab=registry|deadlines|sea|declaration|dataTable`; `&action=…` is an
/// action of the page to run on opening ([VatPage.initialAction]): the «Імпорт
/// вхідних ПН і РК (XML)» processor of «Усе в розділі» and of Ctrl+K opens
/// `/vat?tab=registry&action=importIncoming`.
final vatRoutes = <RouteBase>[
  GoRoute(
    path: VatRoutes.root,
    // A part that writes typed data asks before the page is left
    // (`UnsavedGuard`), whether through the side menu, Ctrl+K, Alt+digit, «←»
    // or the browser.
    onExit: LeaveGuards.onExit,
    pageBuilder: (context, state) {
      final tab = VatTab.parse(state.uri.queryParameters['tab']);
      final action = state.uri.queryParameters['action'];
      return MenuPage(
        key: state.pageKey,
        child: VatPage(
          // A new action is a new page: the action runs once more.
          key: action == null ? ValueKey(tab) : ValueKey((tab, action)),
          initialTab: tab,
          initialAction: action,
        ),
      );
    },
  ),
];
