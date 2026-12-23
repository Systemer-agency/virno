import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/api_docs.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../api_docs_api.dart';
import '../api_docs_frame/api_docs_frame.dart';
import '../api_docs_labels.dart';
import '../api_docs_routes.dart';

/// Recipes for typical tasks (`api.guide` without a topic): what an accountant
/// asks for, the module and the number of calls it takes. Enter opens the steps
/// of the recipe under the cursor.
class ApiGuidesPage extends StatelessWidget {
  const ApiGuidesPage({super.key});

  @override
  Widget build(BuildContext context) {
    return ApiDocsFrame(
      location: ApiDocsRoutes.guidesPath,
      title: 'Рецепти',
      subtitle:
          'Типові завдання бухгалтера кроками: виклики, шаблони параметрів, '
          'очікування. Кожен рецепт доведено YAML-випадком',
      child: const _Guides(),
    );
  }
}

class _Guides extends ConsumerWidget {
  const _Guides();

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final guides = ref.watch(apiGuidesProvider);
    final items = guides.value?.items ?? const <ApiGuideBrief>[];
    return ListBuilder<ApiGuideBrief>(
      id: 'apiDocs.guides',
      focusNode: ApiDocsFrame.mainFocusOf(context),
      value: guides.whenData((g) => g.items),
      onRetry: () => ref.invalidate(apiGuidesProvider),
      rowKey: (g) => g.topic,
      emptyText: 'Рецептів у цій збірці немає',
      actions: (g) => [
        AppAction(
          id: 'open',
          label: 'Відкрити',
          shortcut: AppCommands.open,
          primary: true,
          enabled: g != null,
          run: () async {
            openApiDocs(context, ApiDocsRoutes.guide(g!.topic));
            return null;
          },
        ),
      ],
      columns: [
        GridColumn(
          id: 'label',
          label: 'Завдання',
          flex: 4,
          value: (g) => g.label,
        ),
        GridColumn(
          id: 'topic',
          label: 'Рецепт',
          flex: 2,
          value: (g) => g.topic,
        ),
        GridColumn(
          id: 'module',
          role: ColumnRole.code,
          label: 'Модуль',
          value: (g) => g.module,
        ),
        GridColumn(
          id: 'steps',
          role: ColumnRole.amount,
          label: 'Кроків',
          value: (g) => '${g.steps}',
        ),
        if (items.any((g) => g.readOnly != null || g.unavailable != null))
          GridColumn(
            id: 'readOnly',
            role: ColumnRole.code,
            label: 'Доступ',
            // A recipe the caller may not run whole.
            value: (g) => g.unavailable != null
                ? 'вам недоступний'
                : (g.readOnly ?? false)
                ? 'лише читає'
                : 'записує',
            tooltip: (g) => switch (g.unavailable) {
              final reason? => unavailableText(reason),
              null => '',
            },
          ),
      ],
    );
  }
}
