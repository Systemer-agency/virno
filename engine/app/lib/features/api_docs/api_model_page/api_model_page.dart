import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/api_docs.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../api_docs_api.dart';
import '../api_docs_frame/api_docs_frame.dart';
import '../api_docs_routes.dart';
import '../api_model_list.dart';

/// The model of the whole build: the document types, catalogs, reports,
/// regulated forms and registers of every module (`api.module` for each module
/// in the overview). Enter opens the schema of the type under the cursor.
class ApiModelPage extends ConsumerWidget {
  const ApiModelPage({super.key, this.initialKind});

  /// The tab to open: the `code` of an [ApiModelKind].
  final String? initialKind;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final model = ref.watch(apiModelProvider);
    return ApiDocsFrame(
      location: ApiDocsRoutes.model(),
      title: 'Модель даних',
      subtitle:
          'Типи документів, довідники, звіти, регламентовані форми й регістри '
          'всіх модулів цієї збірки',
      child: AsyncView<ApiModel>(
        value: model,
        onRetry: () => ref.invalidate(apiModelProvider),
        data: (m) => _Model(model: m, initialKind: initialKind),
      ),
    );
  }
}

class _Model extends StatelessWidget {
  const _Model({required this.model, required this.initialKind});

  final ApiModel model;
  final String? initialKind;

  @override
  Widget build(BuildContext context) {
    final first = switch (ApiModelKind.values.indexWhere(
      (k) => k.code == initialKind,
    )) {
      -1 => 0,
      final i => i,
    };
    return SectionTabs(
      initialIndex: first,
      tabs: [
        for (final kind in ApiModelKind.values)
          AppTab(
            kind.label,
            key: Key('api-model-tab-${kind.code}'),
            count: kind.of(model).length,
          ),
      ],
      children: [
        for (final (i, kind) in ApiModelKind.values.indexed)
          ApiModelList(
            id: 'apiDocs.model.${kind.code}',
            kind: kind,
            items: kind.of(model),
            showModule: true,
            // The tab the page opens with has the keyboard.
            focusNode: i == first ? ApiDocsFrame.mainFocusOf(context) : null,
          ),
      ],
    );
  }
}
