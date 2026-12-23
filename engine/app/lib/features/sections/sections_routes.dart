import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/ui/page_frame/page_frame.dart';
import '../../shell/routes.dart';
import 'processor_page/processor_page.dart';
import 'section_page/section_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// `/section/:code`: the page of a business section.
/// `/processor/:section/:code`: a module processor without its own screen (a
/// form built from its method, see [ProcessorPage]).
final sectionsRoutes = <RouteBase>[
  GoRoute(
    path: '/section/:code',
    pageBuilder: (context, state) {
      final code = state.pathParameters['code']!;
      return MenuPage(
        key: state.pageKey,
        child: SectionPage(key: ValueKey('section:$code'), code: code),
      );
    },
  ),
  // Going back from a processor opened directly (by its address, Ctrl+K or a
  // reload) leads to its section: `/processor/:section` has no separate page
  // and leads to `/section/:section`.
  PageBack.parentRoute(
    path: '/processor/:section',
    to: (state) => AppRoutes.section(state.pathParameters['section']!),
    routes: [processorFormRoute],
  ),
];

/// `/processor/:section/:code`: the form of a processor, built from its method
/// ([ProcessorPage]). Like module pages, it takes the month from its address
/// (`shell/month_of_address.dart`).
final processorFormRoute = GoRoute(
  path: ':code',
  pageBuilder: (context, state) {
    final section = state.pathParameters['section']!;
    final code = state.pathParameters['code']!;
    return MenuPage(
      key: state.pageKey,
      child: ProcessorPage(
        key: ValueKey('processor:$section/$code'),
        section: section,
        code: code,
      ),
    );
  },
);
