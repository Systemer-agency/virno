import 'package:flutter/widgets.dart';
import 'package:go_router/go_router.dart';

import '../../core/models/document.dart';
import '../../core/ui/actions/push_page.dart';
import '../../core/ui/unload_guard.dart';
import '../../shell/routes.dart';
import 'document_form_page/document_form_page.dart';
import 'document_journal_page/document_journal_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// [DocumentOpener] of `documentOpenerProvider`: the reference fields of
/// `core/ui` open the document [id] chosen in them in its form over the
/// page (Ctrl+Shift+F4).
Future<void> openDocumentForm(BuildContext context, String id) =>
    pushPage<void>(context, AppRoutes.document(id));

/// `/documents?type=…`, `/documents/new/:type?basedOn=…`, `/documents/:id`.
///
/// Both form routes accept an optional [Document] as `extra` (a copy) to avoid
/// an extra round trip; the address a new document gets on its first save takes
/// a [SavedDocumentRoute]: the document and where the keyboard was in the form.
///
/// Leaving a form with unsaved changes by any route change (the side menu,
/// Ctrl+K, Alt+digit, a link) asks for confirmation, as «←» does: `onExit`
/// calls the form's check registered under the route's `pageKey`
/// ([LeaveGuards]).
final documentsRoutes = <RouteBase>[
  GoRoute(
    path: AppRoutes.documents,
    pageBuilder: (context, state) => MenuPage(
      key: state.pageKey,
      child: DocumentJournalPage(
        type: state.uri.queryParameters['type'],
        query: state.uri.queryParameters,
      ),
    ),
    routes: [
      GoRoute(
        path: 'new/:type',
        onExit: LeaveGuards.onExit,
        builder: (context, state) => DocumentFormPage(
          // Creates a new form for every type and source, because go_router
          // reuses the page (and its state) when only the parameters change.
          key: ValueKey(
            'new:${state.pathParameters['type']}:'
            '${state.uri.queryParameters['basedOn']}'
            '${switch (state.uri.queryParameters['draft']) {
              final String d => ':$d',
              null => '',
            }}',
          ),
          type: state.pathParameters['type'],
          leaveKey: state.pageKey,
          basedOn: state.uri.queryParameters['basedOn'],
          // This is the one-time key of an initial body (PreparedForms). It is
          // gone after a reload, and then the form opens empty.
          draft: state.uri.queryParameters['draft'],
          initial: switch (state.extra) {
            final Document d => d,
            _ => null,
          },
        ),
      ),
      GoRoute(
        path: ':id',
        onExit: LeaveGuards.onExit,
        builder: (context, state) => DocumentFormPage(
          key: ValueKey('document:${state.pathParameters['id']}'),
          id: state.pathParameters['id'],
          leaveKey: state.pageKey,
          initial: switch (state.extra) {
            final Document d => d,
            final SavedDocumentRoute s => s.doc,
            _ => null,
          },
          focus: switch (state.extra) {
            final SavedDocumentRoute s => s.focus,
            _ => null,
          },
          prepared: switch (state.extra) {
            final SavedDocumentRoute s => s.prepared,
            _ => null,
          },
          showPostings: switch (state.extra) {
            final SavedDocumentRoute s => s.showPostings,
            _ => false,
          },
        ),
      ),
    ],
  ),
];
