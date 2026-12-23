import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/json.dart';
import '../../../core/models/api_docs.dart';
import '../../../core/wire_enum.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../../../core/ui/split_pane/split_pane.dart';
import '../api_docs_api.dart';
import '../api_docs_frame/api_docs_frame.dart';
import '../api_docs_labels.dart';
import '../api_docs_parts.dart';
import '../api_docs_routes.dart';
import '../api_spec_view/api_spec_view.dart';
import '../api_docs_view.dart';

/// The page of a method (`api.method`): what it does, its params and result as
/// trees of fields with their rules, its errors with what to do next, real
/// calls from the accounting scenarios, and what comes before and after it.
class ApiMethodPage extends ConsumerWidget {
  const ApiMethodPage({super.key, required this.name});

  final String name;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final method = ref.watch(apiMethodProvider(name));
    final doc = method.value;
    // Uses the namespace page if the namespace is a separate place (`doc` of
    // the engine), otherwise the module page (`vat`).
    final home = doc == null
        ? ApiDocsRoutes.root
        : doc.namespace.isEmpty || doc.namespace == doc.module
        ? ApiDocsRoutes.module(doc.module)
        : ApiDocsRoutes.namespace(doc.namespace);
    return ApiDocsFrame(
      location: home,
      title: name,
      subtitle: doc?.summary,
      parent: home,
      parentLabel: doc == null ? 'До огляду' : 'До переліку методів',
      child: AsyncView<ApiMethodDoc>(
        value: method,
        onRetry: () => ref.invalidate(apiMethodProvider(name)),
        data: (doc) => _Method(view: ApiMethodView(doc)),
      ),
    );
  }
}

class _Method extends StatelessWidget {
  const _Method({required this.view});

  final ApiMethodView view;

  void _openSchema(BuildContext context, String ref) =>
      openApiDocs(context, ApiDocsRoutes.schema(ref));

  void _copied(BuildContext context, String path) =>
      showInfoSnack(context, 'Скопійовано: $path');

  @override
  Widget build(BuildContext context) {
    final doc = view.doc;
    return SectionTabs(
      tabs: [
        const AppTab('Опис', key: Key('api-method-tab-about')),
        AppTab(
          'Параметри',
          key: const Key('api-method-tab-params'),
          count: view.params.length,
        ),
        const AppTab('Результат', key: Key('api-method-tab-result')),
        AppTab(
          'Помилки',
          key: const Key('api-method-tab-errors'),
          count: doc.errors.length,
        ),
        AppTab(
          'Приклади',
          key: const Key('api-method-tab-examples'),
          // Those the answer left out too: they come by another request.
          count: doc.exampleCount,
        ),
        AppTab(
          'Пов\'язані',
          key: const Key('api-method-tab-related'),
          count: view.relations.length,
        ),
        const AppTab(ApiSpecView.tabLabel, key: Key('api-method-tab-spec')),
      ],
      children: [
        _About(doc: doc),
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (doc.paramsFree)
              const NoticeBanner(
                tone: StatusTone.info,
                strip: true,
                dense: true,
                text:
                    'Метод приймає параметри без схеми: сервер не перевіряє '
                    'їх правилами полів.',
              ),
            Expanded(
              child: SchemaTree(
                id: 'apiDocs.params',
                nodes: view.params,
                autofocus: true,
                emptyText: 'Метод не має параметрів',
                onOpenLink: (ref) => _openSchema(context, ref),
                onCopied: (path) => _copied(context, path),
              ),
            ),
          ],
        ),
        SchemaTree(
          id: 'apiDocs.result',
          nodes: view.result,
          autofocus: true,
          onOpenLink: (ref) => _openSchema(context, ref),
          onCopied: (path) => _copied(context, path),
        ),
        _Errors(doc: doc),
        _ExamplesTab(doc: doc),
        _Related(relations: view.relations),
        ApiSpecView(
          call: ApiCall.method(doc.name),
          what: 'Специфікація методу у форматі OpenRPC',
          note:
              'Це опис методу, який отримує ШІ-агент або скрипт, а не формат '
              'відповіді самого методу — його дивіться у вкладці «Результат».',
        ),
      ],
    );
  }
}

/// What the method does and how it behaves.
class _About extends ConsumerWidget {
  const _About({required this.doc});

  final ApiMethodDoc doc;

  static String _paging(JsonMap paging) {
    final r = JsonReader(paging);
    final limit = r.optInt('limitMax');
    final most = limit == null ? '' : '; не більше $limit за раз';
    final style = r.optString('style');
    return switch (parseWire(ApiPagingStyle.values, style)) {
      ApiPagingStyle.offset =>
        'сторінками (limit, offset); усього — у полі '
            '«${r.stringOr('total', 'total')}»$most',
      ApiPagingStyle.cursor =>
        'курсором: параметр «${r.stringOr('cursor', 'cursor')}», наступний — '
            'у полі «${r.stringOr('next', 'next')}»$most',
      null => style ?? '',
    };
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final marks = [
      if (doc.unavailable != null) ApiMark.unavailable,
      if (doc.irreversible)
        ApiMark.irreversible
      else if (doc.confirmText != null)
        ApiMark.confirm,
      if (doc.audience == ApiAudience.client) ApiMark.clientOnly,
      if (doc.stability == ApiStability.beta) ApiMark.beta,
      if (doc.stability == ApiStability.experimental) ApiMark.experimental,
    ];
    return ApiDocsReading(
      focusNode: ApiDocsFrame.mainFocusOf(context),
      children: [
        ApiMethodMarks(
          kind: doc.kind,
          speed: doc.speed,
          speedRule: doc.speedRule,
          effect: doc.effect,
          effectWire: doc.effectWire,
          marks: marks,
        ),
        // Shows that the user reading this may not call the method, with the
        // rejection the call would give.
        if (doc.unavailable case final reason?)
          NoticeBanner(
            key: const Key('api-method-unavailable'),
            tone: StatusTone.warning,
            icon: Icons.lock_outline,
            text: unavailableText(reason),
          ),
        if (doc.summary.isNotEmpty)
          SelectableText(
            doc.summary,
            semanticsLabel: doc.summary,
            style: DsText.strong(context),
          ),
        if (doc.description.isNotEmpty && doc.description != doc.summary)
          SelectableText(doc.description, semanticsLabel: doc.description),
        // Shows the question a user confirms (`x-confirmText`); an irreversible
        // call (`x-irreversible`) always has one.
        if (doc.confirmText case final question?)
          NoticeBanner(
            key: Key(
              doc.irreversible
                  ? 'api-method-irreversible'
                  : 'api-method-confirm',
            ),
            tone: doc.irreversible ? StatusTone.warning : StatusTone.info,
            text: doc.irreversible
                ? 'Дію звичайним шляхом не відкотити: перед викликом агент '
                      'питає людину: «$question».'
                : 'Перед викликом агент питає людину: «$question».',
          ),
        TitledCard(
          title: 'Відомості',
          child: KeyValueList(
            items: [
              KeyValue('Вид', kindHint(doc.kind)),
              if (doc.speed case final speed?
                  when doc.kind == ApiMethodKind.query)
                KeyValue('Швидкість', speedHint(speed, rule: doc.speedRule)),
              KeyValue('Що робить з базою', effectHint(doc.effect)),
              KeyValue('Модуль', doc.module),
              KeyValue('Простір методів', '${doc.namespace}.*'),
              KeyValue('Для кого', audienceLabel(doc.audience)),
              KeyValue('Стабільність', stabilityLabel(doc.stability)),
              if (doc.since.isNotEmpty)
                KeyValue('Назва діє з версії', doc.since),
              if (doc.auditKind case final kind?)
                KeyValue('Запис у журналі змін', kind),
              if (doc.permission case final p?) KeyValue('Право', p),
              if (doc.serverModes.isNotEmpty)
                KeyValue('Режими сервера', doc.serverModes.join(', ')),
              if (doc.paging case final p?)
                KeyValue('Довгий результат', _paging(p)),
              if (doc.refusals.isNotEmpty)
                KeyValue('Відмови з даними', doc.refusals.join(', ')),
              if (doc.examplesFile case final f?)
                KeyValue('Усі приклади (файл репозиторію)', f),
            ],
          ),
        ),
      ],
    );
  }
}

/// The errors the method declares; Enter opens the data schema of the error
/// under the cursor.
class _Errors extends StatelessWidget {
  const _Errors({required this.doc});

  final ApiMethodDoc doc;

  @override
  Widget build(BuildContext context) => ListBuilder<ApiMethodError>(
    id: 'apiDocs.methodErrors',
    value: AsyncValue.data(doc.errors),
    rowKey: (e) => e.key,
    emptyText:
        'Метод не оголошує власних помилок: можливі лише загальні '
        '(вкладка «Помилки» огляду)',
    actions: (e) => [
      AppAction(
        id: 'open',
        label: 'Дані помилки',
        shortcut: AppCommands.open,
        primary: true,
        enabled: e != null,
        hint: 'Схема поля data цієї помилки',
        run: () async {
          openApiDocs(context, ApiDocsRoutes.schema('error:${e!.key}'));
          return null;
        },
      ),
    ],
    columns: [
      GridColumn(
        id: 'code',
        role: ColumnRole.amount,
        label: 'Код',
        value: (e) => e.code?.toString() ?? '',
      ),
      GridColumn(id: 'key', label: 'Випадок', value: (e) => e.key),
      GridColumn(
        id: 'message',
        label: 'Що сталося',
        flex: 2,
        value: (e) => e.message,
      ),
      GridColumn(
        id: 'next',
        label: 'Що робити далі',
        flex: 4,
        value: (e) => e.next,
      ),
    ],
  );
}

/// The «Приклади» tab: the examples from the response or, when the response
/// left some out to stay within its budget (`examplesOmitted`; `policy.set`
/// includes none at all), every example, requested immediately by a second
/// request (`api.method {name, exampleFrom}`). There is nothing to press: the
/// list is there when the tab opens. «Специфікація (JSON)» keeps the usual
/// response.
class _ExamplesTab extends ConsumerWidget {
  const _ExamplesTab({required this.doc});

  final ApiMethodDoc doc;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final omitted = doc.examplesOmitted;
    if (omitted == null) return _Examples(doc: doc, examples: doc.examples);
    final all = ref.watch(apiMethodExamplesProvider(doc.name));
    return AsyncView<List<ApiExample>>(
      value: all,
      onRetry: () => ref.invalidate(apiMethodExamplesProvider(doc.name)),
      data: (examples) =>
          _Examples(doc: doc, examples: examples, separate: omitted.total),
    );
  }
}

/// The calls of the method from the accounting scenarios: the list on top and
/// the call under the cursor below, with the request and the response as
/// JSON-RPC, each with «Скопіювати».
class _Examples extends StatefulWidget {
  const _Examples({
    required this.doc,
    required this.examples,
    this.separate = 0,
  });

  final ApiMethodDoc doc;
  final List<ApiExample> examples;

  /// How many of [examples] came from a separate request (the method's response
  /// left them out to stay within its budget).
  final int separate;

  @override
  State<_Examples> createState() => _ExamplesState();
}

class _ExamplesState extends State<_Examples> {
  int _selected = 0;

  static const _copyAnswer = PrimaryActivator(
    LogicalKeyboardKey.keyC,
    shift: true,
  );

  /// «Приклади окремим запитом»: what an agent reading the API needs to know,
  /// namely that the method description left them out and which call returns
  /// them.
  static String _separateText(int n, String name) {
    final which = n == 1
        ? 'Приклад не вмістився'
        : 'Приклади ($n) не вмістилися';
    return '$which у відповідь api.method разом з описом методу: '
        'їх завантажено окремим запитом — api.method {name: "$name", '
        'exampleFrom: …}.';
  }

  String _request(ApiExample e) => prettyJson({
    'jsonrpc': '2.0',
    'id': 1,
    'method': widget.doc.name,
    'params': e.params,
  });

  String _answer(ApiExample e) => prettyJson({
    'jsonrpc': '2.0',
    'id': 1,
    if (e.error case final error?) 'error': error else 'result': e.result,
  });

  @override
  Widget build(BuildContext context) {
    final examples = widget.examples;
    if (examples.isEmpty) {
      return const EmptyState(
        icon: Icons.data_object,
        message:
            'Прикладів викликів немає: жоден YAML-випадок не викликає '
            'цей метод.',
      );
    }
    final current = examples[_selected.clamp(0, examples.length - 1)];
    return ActionHost(
      actions: [
        AppAction(
          id: 'copyRequest',
          label: 'Скопіювати запит',
          shortcut: copyShortcut,
          primary: true,
          run: () async {
            await copyApiText(context, _request(current), 'Запит скопійовано');
            return null;
          },
        ),
        AppAction(
          id: 'copyAnswer',
          label: 'Скопіювати відповідь',
          shortcut: _copyAnswer,
          run: () async {
            await copyApiText(
              context,
              _answer(current),
              'Відповідь скопійовано',
            );
            return null;
          },
        ),
      ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Padding(padding: DsPage.toolbar, child: ActionButtons()),
          if (widget.separate > 0)
            NoticeBanner(
              key: const Key('api-method-examples-separate'),
              tone: StatusTone.info,
              strip: true,
              dense: true,
              text: _separateText(widget.separate, widget.doc.name),
            ),
          const SizedBox(height: DsSpace.md),
          Expanded(
            child: SplitPane(
              id: 'apiDocs.examples',
              initialSecond: 0.62,
              first: DenseTable<ApiExample>(
                key: const Key('api-method-examples'),
                semanticsId: 'apiDocs.examples',
                autofocus: true,
                rows: examples,
                onSelectionChanged: (i, _) => setState(() => _selected = i),
                columns: [
                  GridColumn(
                    id: 'name',
                    label: 'Виклик',
                    flex: 4,
                    sortable: false,
                    value: (e) => e.name,
                  ),
                  GridColumn(
                    id: 'isError',
                    role: ColumnRole.code,
                    label: 'Чим закінчився',
                    sortable: false,
                    value: (e) => switch (e.errorCode) {
                      final code? => 'помилка $code',
                      null => e.isError ? 'помилка' : 'успішно',
                    },
                  ),
                  GridColumn(
                    id: 'description',
                    label: 'Звідки',
                    flex: 5,
                    sortable: false,
                    value: (e) => e.description,
                  ),
                ],
              ),
              second: ApiDocsReading(
                key: ValueKey('api-method-example-$_selected'),
                children: [
                  if (current.truncated)
                    const NoticeBanner(
                      tone: StatusTone.info,
                      dense: true,
                      text:
                          'Довгі списки значень у прикладі скорочено: '
                          'повний виклик — у YAML-випадку.',
                    ),
                  ApiCodeBlock(
                    title: 'Запит',
                    text: _request(current),
                    copyKey: const Key('api-example-copy-request'),
                    copied: 'Запит скопійовано',
                    note: current.description,
                  ),
                  ApiCodeBlock(
                    title: current.isError ? 'Відповідь: помилка' : 'Відповідь',
                    text: _answer(current),
                    copyKey: const Key('api-example-copy-answer'),
                    copied: 'Відповідь скопійовано',
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// What comes before and after the method, its recipes and the methods of
/// the same entity: Enter opens the row under the cursor.
class _Related extends StatelessWidget {
  const _Related({required this.relations});

  final List<ApiRelation> relations;

  @override
  Widget build(BuildContext context) => ListBuilder<ApiRelation>(
    id: 'apiDocs.methodRelated',
    value: AsyncValue.data(relations),
    rowKey: (r) => '${r.kind.name}:${r.target}',
    emptyText: 'Пов\'язаних методів і рецептів немає',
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
