import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/ui/form_builder/form_focus_place.dart';
import '../../core/ui/unload_guard.dart';
import '../../shell/routes.dart';
import 'catalog_item_page/catalog_item_page.dart';
import 'catalog_list_page/catalog_list_page.dart';
import 'catalog_types_page/catalog_types_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// `/catalogs`, `/catalogs/:type`, `/catalogs/:type/new`,
/// `/catalogs/:type/:id`; the last takes a [FormFocusPlace] as `extra`: where
/// focus was in the card of a new item before its first save gave it this
/// address.
///
/// Leaving a card with unsaved changes by any route change (the side menu,
/// Ctrl+K, Alt+digit, a link, the browser history) asks just as «←» does:
/// `onExit` calls the card's check registered under the route's `pageKey`
/// ([LeaveGuards]).
final catalogsRoutes = <RouteBase>[
  GoRoute(
    path: AppRoutes.catalogs,
    pageBuilder: (context, state) => const MenuPage(child: CatalogTypesPage()),
    routes: [
      GoRoute(
        path: ':type',
        pageBuilder: (context, state) {
          final type = state.pathParameters['type']!;
          return MenuPage(
            key: state.pageKey,
            child: CatalogListPage(key: ValueKey(type), type: type),
          );
        },
        routes: [
          GoRoute(
            path: 'new',
            onExit: LeaveGuards.onExit,
            builder: (context, state) => CatalogItemPage(
              key: ValueKey(
                'new:${state.pathParameters['type']}:${state.uri.query}',
              ),
              type: state.pathParameters['type']!,
              parent: state.uri.queryParameters['parent'],
              group: state.uri.queryParameters['group'] == '1',
              copyOf: state.uri.queryParameters['copyOf'],
              leaveKey: state.pageKey,
              // The one-time key of an initial body (PreparedForms) is gone
              // after a reload, and the card then opens empty.
              draft: state.uri.queryParameters['draft'],
              // These are values for the new item (`?counterparty=<id>`).
              query: state.uri.queryParameters,
            ),
          ),
          GoRoute(
            path: ':id',
            onExit: LeaveGuards.onExit,
            builder: (context, state) => CatalogItemPage(
              key: ValueKey(
                'item:${state.pathParameters['type']}:'
                '${state.pathParameters['id']}',
              ),
              type: state.pathParameters['type']!,
              id: state.pathParameters['id'],
              leaveKey: state.pageKey,
              // On the address a new item gets with its first save, focus goes
              // back to where it was in the card.
              focus: switch (state.extra) {
                final FormFocusPlace f => f,
                final SavedCatalogItemRoute s => s.focus,
                _ => null,
              },
              // A card with an initial body keeps reporting on this page.
              prepared: switch (state.extra) {
                final SavedCatalogItemRoute s => s.prepared,
                _ => null,
              },
            ),
          ),
        ],
      ),
    ],
  ),
];
