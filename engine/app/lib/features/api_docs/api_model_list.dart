import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/models/api_docs.dart';
import '../../core/ui/actions/app_action.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/dense_table/dense_table.dart';
import '../../core/ui/list_builder/list_builder.dart';
import 'api_docs_frame/api_docs_frame.dart';
import 'api_docs_parts.dart';
import 'api_docs_routes.dart';

/// The kinds of the model in the order of their tabs.
enum ApiModelKind {
  documents('documents', 'Документи', ApiSchemaKind.doc),
  catalogs('catalogs', 'Довідники', ApiSchemaKind.catalog),
  reports('reports', 'Звіти', ApiSchemaKind.report),
  regforms('regforms', 'Регламентовані форми', ApiSchemaKind.regform),
  registers('registers', 'Регістри', null);

  const ApiModelKind(this.code, this.label, this.schema);

  /// The `?kind=` value on the model page.
  final String code;
  final String label;

  /// The `ref` kind of `api.schema`; `null` if the kind has no separate schema
  /// (registers are just a list to read).
  final ApiSchemaKind? schema;

  List<ApiModelItem> of(ApiModel model) => switch (this) {
    documents => model.documentTypes,
    catalogs => model.catalogTypes,
    reports => model.reports,
    regforms => model.regforms,
    registers => model.registers,
  };
}

/// The types of one kind of the model: Enter opens the schema of the type
/// under the cursor (`api.schema`), Ctrl+C copies its `ref`.
class ApiModelList extends StatelessWidget {
  const ApiModelList({
    super.key,
    required this.id,
    required this.kind,
    required this.items,
    this.showModule = false,
    this.focusNode,
  });

  /// The list id (for its stored sort and `grid:<id>`).
  final String id;
  final ApiModelKind kind;
  final List<ApiModelItem> items;

  /// Set for the model of the whole build: the module of each type is then a
  /// column.
  final bool showModule;

  /// The focus node of the list (the main part of a page).
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final schema = kind.schema;
    return ListBuilder<ApiModelItem>(
      id: id,
      focusNode: focusNode,
      value: AsyncValue.data(items),
      rowKey: (i) => i.code,
      emptyText: 'Немає',
      actions: schema == null
          ? null
          : (i) => [
              AppAction(
                id: 'open',
                label: 'Поля',
                shortcut: AppCommands.open,
                primary: true,
                enabled: i != null,
                hint: 'Схема: поля, правила й пов\'язані методи',
                run: () async {
                  openApiDocs(
                    context,
                    ApiDocsRoutes.schema(schema.ref(i!.code)),
                  );
                  return null;
                },
              ),
              AppAction(
                id: 'copyRef',
                label: 'Скопіювати посилання',
                shortcut: copyShortcut,
                enabled: i != null,
                run: () async {
                  final ref = schema.ref(i!.code);
                  await copyApiText(context, ref, 'Скопійовано: $ref');
                  return null;
                },
              ),
            ],
      columns: [
        GridColumn(id: 'code', label: 'Код', flex: 2, value: (i) => i.code),
        GridColumn(id: 'label', label: 'Назва', flex: 4, value: (i) => i.label),
        if (kind == ApiModelKind.documents) ...[
          GridColumn(
            id: 'postable',
            role: ColumnRole.code,
            label: 'Проводиться',
            value: (i) => (i.postable ?? false) ? 'так' : 'ні',
          ),
          GridColumn(
            id: 'commands',
            label: 'Команди форми',
            flex: 3,
            value: (i) => i.commands.map((c) => c.label).join(', '),
            tooltip: (i) =>
                [for (final c in i.commands) '${c.label} — ${c.method}']
                    .join('\n'),
          ),
        ],
        if (kind == ApiModelKind.reports)
          GridColumn(
            id: 'required',
            label: 'Обов\'язкові параметри',
            flex: 2,
            sortable: false,
            value: (i) => i.required.join(', '),
            tooltip: (i) => i.required.isEmpty
                ? ''
                : '${i.required.join(', ')}\nБез них report.run відмовить; '
                      'усі параметри — у схемі звіту',
          ),
        if (showModule)
          GridColumn(
            id: 'module',
            role: ColumnRole.code,
            label: 'Модуль',
            value: (i) => i.module,
          ),
      ],
    );
  }
}
