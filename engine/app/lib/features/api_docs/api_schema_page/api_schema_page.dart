import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/json.dart';
import '../../../core/models/api_docs.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../api_docs_api.dart';
import '../api_docs_frame/api_docs_frame.dart';
import '../api_docs_labels.dart';
import '../api_docs_routes.dart';
import '../api_docs_slots.dart';
import '../api_docs_view.dart';
import '../api_spec_view/api_spec_view.dart';
import '../api_model_list.dart';

/// A schema of the model (`api.schema`): the body of a document type (the
/// fields of its header and tables, its commands, print forms and base
/// documents), a catalog item, the params of a report, a regulated form, a
/// shared schema or the data of an error. A module may show a kind of schema
/// its own way before its fields ([apiSchemaView]: a calculation rule of the
/// explanations of another edition).
class ApiSchemaPage extends ConsumerStatefulWidget {
  const ApiSchemaPage({
    super.key,
    required this.schemaRef,
    this.initialPurpose,
  });

  /// `doc:<type>`, `catalog:<type>`, `report:<code>`, `regform:<form>`,
  /// `schema:<Name>`, `error:<KEY>`, `calcRule:<code>`.
  final String schemaRef;

  /// `SAVE` | `POST` of a document, `ITEM` | `GROUP` of a catalog.
  final String? initialPurpose;

  @override
  ConsumerState<ApiSchemaPage> createState() => _ApiSchemaPageState();
}

class _ApiSchemaPageState extends ConsumerState<ApiSchemaPage> {
  late final _kind = ApiSchemaKind.of(widget.schemaRef);
  late final _purposes = schemaPurposes(_kind);
  late String? _purpose = _purposes.any((p) => p.$1 == widget.initialPurpose)
      ? widget.initialPurpose
      : _purposes.firstOrNull?.$1;

  /// The model tab the kind is listed on; `null` for a shared schema or an
  /// error, which are reached from a method.
  ApiModelKind? get _modelKind => switch (_kind) {
    ApiSchemaKind.doc => ApiModelKind.documents,
    ApiSchemaKind.catalog => ApiModelKind.catalogs,
    ApiSchemaKind.report => ApiModelKind.reports,
    ApiSchemaKind.regform => ApiModelKind.regforms,
    ApiSchemaKind.schema ||
    ApiSchemaKind.error ||
    ApiSchemaKind.calcRule => null,
  };

  @override
  Widget build(BuildContext context) {
    final key = (widget.schemaRef, _purpose);
    final schema = ref.watch(apiSchemaProvider(key));
    final doc = schema.value;
    final module = doc == null ? '' : _moduleOf(doc);
    final model = _modelKind;
    return ApiDocsFrame(
      location: model == null ? ApiDocsRoutes.root : ApiDocsRoutes.model(),
      title: doc == null || doc.title.isEmpty ? widget.schemaRef : doc.title,
      subtitle: [
        schemaKindLabel(_kind),
        widget.schemaRef,
        if (module.isNotEmpty) 'модуль $module',
      ].join(' · '),
      parent: model == null
          ? ApiDocsRoutes.root
          : ApiDocsRoutes.model(kind: model.code),
      parentLabel: model == null ? 'До огляду' : 'До моделі даних',
      child: AsyncView<ApiSchemaDoc>(
        value: schema,
        onRetry: () => ref.invalidate(apiSchemaProvider(key)),
        data: (doc) => _Schema(
          call: ApiCall.schema(widget.schemaRef, purpose: _purpose),
          view: ApiSchemaView(doc),
          part: apiSchemaPartOf(ref.watch(activeModulesProvider), doc),
          purposes: _purposes,
          purpose: _purpose,
          onPurpose: (p) => setState(() => _purpose = p),
        ),
      ),
    );
  }

  /// The module of the schema; a regulated form names it in `x-form`.
  static String _moduleOf(ApiSchemaDoc doc) => doc.module.isNotEmpty
      ? doc.module
      : JsonReader(doc.form ?? const {}).stringOr('module', '');
}

class _Schema extends StatelessWidget {
  const _Schema({
    required this.call,
    required this.view,
    required this.part,
    required this.purposes,
    required this.purpose,
    required this.onPurpose,
  });

  /// What the page requested from `api.schema`.
  final ApiCall call;
  final ApiSchemaView view;

  /// What a module shows of the schema before its fields.
  final ApiSchemaPart? part;
  final List<(String, String)> purposes;
  final String? purpose;
  final ValueChanged<String> onPurpose;

  @override
  Widget build(BuildContext context) {
    final doc = view.doc;
    final part = this.part;
    final relations = [...view.relations, ...?part?.relations(doc)];
    final facts = _factsOf(doc);
    final fields = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (doc.error case final error?)
          NoticeBanner(
            key: const Key('api-schema-error'),
            tone: StatusTone.info,
            strip: true,
            text: [
              if (error.code != null) 'Код ${error.code}',
              error.message,
            ].join(' — '),
            details: [if (error.next.isNotEmpty) 'Що робити: ${error.next}'],
          ),
        // Lists the actions of the type that the user may not perform.
        if (doc.actions.where((a) => a.unavailable != null).toList()
            case final refused when refused.isNotEmpty)
          NoticeBanner(
            key: const Key('api-schema-unavailable'),
            tone: StatusTone.warning,
            icon: Icons.lock_outline,
            strip: true,
            text:
                'Вам недоступно: '
                '${refused.map((a) => '«${a.label}»').join(', ')}.',
            details: distinctDetails('', [
              for (final a in refused) a.unavailable!,
            ]),
          ),
        if (purposes.isNotEmpty || facts.isNotEmpty)
          Padding(
            padding: DsPage.toolbar,
            child: Wrap(
              spacing: DsSpace.xxl,
              runSpacing: DsSpace.md,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                if (purposes.isNotEmpty)
                  AppSegmented<String>(
                    key: const Key('api-schema-purpose'),
                    segments: [
                      for (final (value, label) in purposes)
                        AppSegment(
                          value,
                          label,
                          key: Key('api-schema-purpose-$value'),
                        ),
                    ],
                    selected: purpose ?? purposes.first.$1,
                    onChanged: onPurpose,
                  ),
                if (facts.isNotEmpty)
                  KeyValueList(items: facts, layout: KeyValueLayout.wrap),
              ],
            ),
          ),
        if (purposes.isNotEmpty || facts.isNotEmpty)
          const SizedBox(height: DsSpace.md),
        Expanded(
          child: SchemaTree(
            id: 'apiDocs.schema',
            nodes: view.nodes,
            // With a module's part, the page opens on that part, and the fields
            // are on the second tab.
            focusNode: part == null ? ApiDocsFrame.mainFocusOf(context) : null,
            onOpenLink: (ref) =>
                openApiDocs(context, ApiDocsRoutes.schema(ref)),
            onCopied: (path) => showInfoSnack(context, 'Скопійовано: $path'),
          ),
        ),
      ],
    );
    final fieldsTab = doc.error != null
        ? 'Дані помилки'
        : part?.fieldsTab ?? 'Поля';
    return SectionTabs(
      tabs: [
        if (part != null) AppTab(part.tab, key: part.tabKey),
        AppTab(fieldsTab, key: const Key('api-schema-tab-fields')),
        if (relations.isNotEmpty)
          AppTab(
            'Методи і зв\'язки',
            key: const Key('api-schema-tab-related'),
            count: relations.length,
          ),
        const AppTab(ApiSpecView.tabLabel, key: Key('api-schema-tab-spec')),
      ],
      children: [
        if (part != null)
          part.build(context, doc, ApiDocsFrame.mainFocusOf(context)),
        fields,
        if (relations.isNotEmpty) _Related(relations: relations),
        ApiSpecView(
          call: call,
          what: part?.specWhat ?? 'Схема типу у форматі JSON Schema',
          note:
              part?.specNote(fieldsTab) ??
              'Це опис типу, який отримує ШІ-агент або скрипт; ті самі поля '
                  'деревом — у вкладці «$fieldsTab».',
        ),
      ],
    );
  }

  /// What the type is beyond its fields.
  static List<KeyValue> _factsOf(ApiSchemaDoc doc) {
    final form = JsonReader(doc.form ?? const {});
    String yesNo(bool v) => v ? 'так' : 'ні';
    final open = [
      for (final a in doc.actions)
        if (a.unavailable == null) a.label,
    ];
    return [
      if (doc.actions.isNotEmpty)
        KeyValue('Вам доступно', open.isEmpty ? 'нічого' : open.join(', ')),
      if (doc.postable case final p?) KeyValue('Проводиться', yesNo(p)),
      if (doc.printForms.isNotEmpty)
        KeyValue('Друковані форми', doc.printForms.join(', ')),
      if (doc.hierarchical case final h?) KeyValue('З групами', yesNo(h)),
      if (doc.orgScoped case final o?)
        KeyValue('Окремо для кожної організації', yesNo(o)),
      if (form.optString('norm') case final norm?) KeyValue('Норма', norm),
      if (form.stringList('periodKinds') case final kinds when kinds.isNotEmpty)
        KeyValue('Періоди', kinds.join(', ')),
      if (form.optString('validFrom') case final from?)
        KeyValue('Діє', switch (form.optString('validTo')) {
          final to? => 'з $from до $to',
          null => 'з $from',
        }),
      if (form.stringList('annexes') case final annexes when annexes.isNotEmpty)
        KeyValue('Додатки', annexes.join(', ')),
    ];
  }
}

/// The methods that take the body, the commands of the form, the types the
/// document is entered on the basis of: Enter opens the row under the
/// cursor.
class _Related extends StatelessWidget {
  const _Related({required this.relations});

  final List<ApiRelation> relations;

  @override
  Widget build(BuildContext context) => ListBuilder<ApiRelation>(
    id: 'apiDocs.schemaRelated',
    value: AsyncValue.data(relations),
    rowKey: (r) => '${r.kind.name}:${r.target}',
    actions: (r) => [
      AppAction(
        id: 'open',
        label: 'Відкрити',
        shortcut: AppCommands.open,
        primary: true,
        enabled: r != null,
        run: () async {
          openApiDocs(context, r!.location);
          return null;
        },
      ),
    ],
    columns: [
      GridColumn(id: 'kind', label: 'Зв\'язок', value: (r) => r.kind.label),
      GridColumn(id: 'target', label: 'Назва', flex: 2, value: (r) => r.target),
      GridColumn(
        id: 'summary',
        label: 'Що робить',
        flex: 4,
        value: (r) => r.summary,
      ),
    ],
  );
}
