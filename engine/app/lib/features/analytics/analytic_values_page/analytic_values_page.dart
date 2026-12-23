import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../catalogs/catalog_list_page/catalog_list_page.dart';
import '../analytics_api.dart';

/// The list of values of one analytics type (`/catalogs/analytics/<code>`),
/// opened from the row of the type on «Довідники → Аналітика» or by a module's
/// shortcut (`AnalyticTypeDecl::place`).
///
/// A type with its own list shows its objects (`analytic_object` of the type):
/// Ins creates one of the type, and its card is titled by the type («Проєкт:
/// Альфа»). A type whose values are the items of a catalog shows that catalog.
/// The list is the program's standard catalog list: search, groups (the stages
/// of a project), sorting, Ins / F9 / F2 / Del.
class AnalyticValuesPage extends ConsumerWidget {
  const AnalyticValuesPage({super.key, required this.type});

  /// The code of the type.
  final String type;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final types = ref.watch(analyticTypesProvider);
    return AsyncView<List<CatalogItem>>(
      value: types,
      onRetry: () => ref.invalidate(analyticTypesProvider),
      data: (all) {
        final item = all.where((t) => t.code == type).firstOrNull;
        if (item == null) {
          return PageFrame(
            title: 'Вид аналітики не знайдено',
            child: EmptyState(message: 'У базі немає виду аналітики «$type»'),
          );
        }
        final values = valuesOf(item);
        final meta = ref.watch(catalogTypeProvider(values.catalog));
        return AsyncView<CatalogTypeMeta?>(
          value: meta,
          onRetry: () => ref.invalidate(catalogTypesProvider),
          data: (m) => m == null
              ? PageFrame(
                  title: item.display,
                  child: EmptyState(
                    message:
                        'Значення виду «${item.display}» недоступні: '
                        'у програмі немає модуля з їхнім довідником',
                  ),
                )
              : CatalogListView(
                  key: ValueKey('analytic-values:$type'),
                  meta: m,
                  subtype: values.subtype,
                  title: namesOf(item),
                ),
        );
      },
    );
  }
}

/// The plural name of the type's values («Проєкти»), otherwise its name.
String namesOf(CatalogItem type) {
  final many = type.data[AnalyticTypeFields.nameMany];
  return many is String && many.isNotEmpty ? many : type.display;
}
