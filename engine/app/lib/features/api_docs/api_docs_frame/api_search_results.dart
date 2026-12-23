import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/api_docs.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../api_docs_api.dart';
import '../api_docs_labels.dart';
import '../api_docs_routes.dart';
import 'api_docs_frame.dart';

/// The results of `api.search {query}`: methods, document types, catalogs,
/// reports with their params, regulated forms, calculation rules and recipes,
/// best first; Enter opens the row under the cursor. Above the list are the
/// words the search used and where it looks (`hint`: the description of the
/// API, not the data of the database).
class ApiSearchResults extends ConsumerWidget {
  const ApiSearchResults({super.key, required this.query, this.focusNode});

  final String query;

  /// The focus node of the list: ↓ and Enter in the search field lead here.
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final found = ref.watch(apiSearchProvider(query));
    final result = found.value;
    final list = ListBuilder<ApiSearchHit>(
      id: 'apiDocs.search',
      value: found.whenData((r) => r.items),
      onRetry: () => ref.invalidate(apiSearchProvider(query)),
      rowKey: (h) => '${h.kindWire}:${h.ref}',
      focusNode: focusNode,
      emptyText:
          'За запитом «$query» в описі API нічого не знайдено. Спробуйте '
          'інше слово («накладна», «амортизація») або назву методу '
          'англійською (doc.post).',
      actions: (hit) {
        final location = hit == null ? null : ApiDocsRoutes.ofHit(hit);
        return [
          AppAction(
            id: 'open',
            label: 'Відкрити',
            shortcut: AppCommands.open,
            primary: true,
            enabled: location != null,
            hint: hit != null && location == null
                ? 'Вид «${hit.kindWire}» ця версія програми не відкриває'
                : null,
            run: () async {
              openApiDocs(context, location!);
              return null;
            },
          ),
        ];
      },
      filters: result == null
          ? null
          : Text(
              [
                if (result.total > result.items.length)
                  'Показано ${result.items.length} найкращих із '
                      '${result.total}: уточніть запит'
                else
                  'Знайдено: ${result.total}',
                if (result.words.isNotEmpty)
                  'шукали за словами: ${result.words.join(', ')}',
              ].join(' · '),
              key: const Key('api-search-summary'),
              style: DsText.muted(context),
            ),
      columns: [
        GridColumn(
          role: ColumnRole.code,
          id: 'kind',
          label: 'Вид',
          value: (h) => searchKindLabel(h.kind),
          tooltip: (h) => h.kind == null
              ? 'Вид «${h.kindWire}»: ця версія програми його не знає й не '
                    'відкриває'
              : '',
        ),
        GridColumn(
          id: 'label',
          label: 'Назва',
          flex: 3,
          // What the caller may not call or run; the reason
          // is on its page.
          value: (h) =>
              h.unavailable ? '${h.label} · вам недоступний' : h.label,
          tooltip: (h) => h.unavailable
              ? 'Вам недоступно: причина — на сторінці, що відкривається'
              : '',
        ),
        GridColumn(
          id: 'ref',
          label: 'Що відкрити',
          flex: 2,
          value: (h) => h.ref,
        ),
        // Shows the params of `report.run` in the order of the report's form;
        // «?» means optional (the hint above says so).
        GridColumn(
          id: 'params',
          label: 'Параметри',
          flex: 2,
          sortable: false,
          value: (h) => h.params.join(', '),
        ),
        GridColumn(
          role: ColumnRole.code,
          id: 'module',
          label: 'Модуль',
          value: (h) => h.module,
        ),
        GridColumn(
          role: ColumnRole.amount,
          id: 'score',
          label: 'Збіг',
          value: (h) => '${h.score}',
        ),
      ],
    );
    final hint = result?.hint ?? '';
    if (hint.isEmpty) return list;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        NoticeBanner(
          key: const Key('api-search-hint'),
          tone: StatusTone.info,
          strip: true,
          text: hint,
        ),
        Expanded(child: list),
      ],
    );
  }
}
