import 'package:material_ui/material_ui.dart';

import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../api_docs_frame/api_docs_frame.dart';
import '../api_docs_routes.dart';

/// The search of «Опис API» by its address (`/api-docs/search?q=…`): the frame
/// opens with [query] in its search and shows the results of `api.search`;
/// without a query it shows what can be searched for.
class ApiSearchPage extends StatelessWidget {
  const ApiSearchPage({super.key, this.query = ''});

  final String query;

  @override
  Widget build(BuildContext context) => ApiDocsFrame(
    location: ApiDocsRoutes.root,
    title: 'Пошук',
    initialQuery: query,
    searchFirst: true,
    child: const EmptyState(
      icon: DsIcons.search,
      message:
          'Наберіть слова: назву методу (doc.post), документа («податкова '
          'накладна»), довідника, звіту (ОСВ), форми ДПС чи завдання '
          '(«закрити місяць»).',
    ),
  );
}
