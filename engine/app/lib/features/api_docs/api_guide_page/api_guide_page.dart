import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/api_docs.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/split_pane/split_pane.dart';
import '../api_docs_api.dart';
import '../api_docs_frame/api_docs_frame.dart';
import '../api_docs_labels.dart';
import '../api_docs_parts.dart';
import '../api_docs_routes.dart';
import '../api_spec_view/api_spec_view.dart';
import '../../../core/format/plural.dart';

/// A recipe (`api.guide {topic}`): the calls in order with the templates
/// of their params, what each step keeps and what its result must be, the
/// norms and the notes.
class ApiGuidePage extends ConsumerWidget {
  const ApiGuidePage({super.key, required this.topic});

  final String topic;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final guide = ref.watch(apiGuideProvider(topic));
    final g = guide.value;
    return ApiDocsFrame(
      location: ApiDocsRoutes.guidesPath,
      title: g == null || g.label.isEmpty ? topic : g.label,
      subtitle: [
        'Рецепт $topic',
        if (g != null && g.module.isNotEmpty) 'модуль ${g.module}',
        if (g != null)
          '${g.steps.length} '
              '${pluralForm(g.steps.length, 'крок', 'кроки', 'кроків')}',
        if (g?.readOnly case final readOnly?)
          readOnly ? 'лише читає' : 'записує',
        if (g?.unavailable != null) 'вам недоступний',
      ].join(' · '),
      parent: ApiDocsRoutes.guidesPath,
      parentLabel: 'До рецептів',
      child: AsyncView<ApiGuide>(
        value: guide,
        onRetry: () => ref.invalidate(apiGuideProvider(topic)),
        data: (g) => _withUnavailable(
          g,
          SectionTabs(
            tabs: [
              AppTab(
                'Кроки',
                key: const Key('api-guide-tab-steps'),
                count: g.steps.length,
              ),
              const AppTab('Про рецепт', key: Key('api-guide-tab-about')),
              const AppTab(
                ApiSpecView.tabLabel,
                key: Key('api-guide-tab-spec'),
              ),
            ],
            children: [
              _Steps(guide: g),
              _About(guide: g),
              ApiSpecView(
                call: ApiCall.guide(topic),
                what: 'Рецепт',
                note:
                    'Так рецепт бачить ШІ-агент або скрипт: кроки з шаблонами '
                    'параметрів, що зберегти й чого чекати.',
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// [page] below the reason the caller may not run the recipe (the first step
  /// the user or the token may not call).
  static Widget _withUnavailable(ApiGuide g, Widget page) {
    final reason = g.unavailable;
    if (reason == null) return page;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        NoticeBanner(
          key: const Key('api-guide-unavailable'),
          tone: StatusTone.warning,
          icon: DsIcons.lock,
          strip: true,
          text: unavailableText(reason),
        ),
        Expanded(child: page),
      ],
    );
  }
}

/// The steps: the list on top, the step under the cursor below. Enter
/// opens the method the step calls, Ctrl+C copies its params.
class _Steps extends StatefulWidget {
  const _Steps({required this.guide});

  final ApiGuide guide;

  @override
  State<_Steps> createState() => _StepsState();
}

class _StepsState extends State<_Steps> {
  int _selected = 0;

  @override
  Widget build(BuildContext context) {
    final steps = widget.guide.steps;
    if (steps.isEmpty) {
      return const EmptyState(message: 'Рецепт не має кроків');
    }
    final at = _selected.clamp(0, steps.length - 1);
    final step = steps[at];
    final params = prettyJson(step.params ?? const <String, Object?>{});
    void open() => openApiDocs(context, ApiDocsRoutes.method(step.call));
    return ActionHost(
      actions: [
        AppAction(
          id: 'open',
          label: 'Метод кроку',
          shortcut: AppCommands.open,
          primary: true,
          hint: 'Опис методу ${step.call}',
          run: () async {
            open();
            return null;
          },
        ),
        AppAction(
          id: 'copyParams',
          label: 'Скопіювати параметри',
          shortcut: copyShortcut,
          run: () async {
            await copyApiText(context, params, 'Параметри кроку скопійовано');
            return null;
          },
        ),
      ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Padding(padding: DsPage.toolbar, child: ActionButtons()),
          const SizedBox(height: DsSpace.md),
          Expanded(
            child: SplitPane(
              id: 'apiDocs.guideSteps',
              initialSecond: 0.55,
              first: DenseTable<(int, ApiGuideStep)>(
                key: const Key('api-guide-steps'),
                semanticsId: 'apiDocs.guideSteps',
                focusNode: ApiDocsFrame.mainFocusOf(context),
                rows: [for (final (i, s) in steps.indexed) (i, s)],
                rowKey: (r) => r.$1,
                onSelectionChanged: (_, r) => setState(() => _selected = r.$1),
                onActivate: (_, r) {
                  setState(() => _selected = r.$1);
                  openApiDocs(context, ApiDocsRoutes.method(r.$2.call));
                },
                columns: [
                  GridColumn(
                    id: 'no',
                    role: ColumnRole.amount,
                    label: '№',
                    sortable: false,
                    value: (r) => '${r.$1 + 1}',
                  ),
                  GridColumn(
                    id: 'step',
                    label: 'Крок',
                    flex: 4,
                    sortable: false,
                    value: (r) => r.$2.title,
                  ),
                  GridColumn(
                    id: 'call',
                    label: 'Виклик',
                    flex: 3,
                    sortable: false,
                    value: (r) => r.$2.call,
                  ),
                  GridColumn(
                    id: 'note',
                    label: 'Примітка',
                    flex: 4,
                    sortable: false,
                    value: (r) => r.$2.note ?? '',
                  ),
                ],
              ),
              second: ApiDocsReading(
                key: ValueKey('api-guide-step-$at'),
                children: [
                  SectionTitle('Крок ${at + 1}. ${step.title}', maxLines: 2),
                  if (step.note case final note? when note.isNotEmpty)
                    Text(note),
                  ApiCodeBlock(
                    title: 'Виклик ${step.call}: параметри',
                    text: params,
                    copyKey: const Key('api-guide-copy-params'),
                    copied: 'Параметри кроку скопійовано',
                  ),
                  if (step.save.isNotEmpty)
                    TitledCard(
                      title: 'Що зберегти з результату',
                      subtitle:
                          'Ім\'я для наступних кроків ← JSON Pointer у '
                          'результаті',
                      child: KeyValueList(
                        items: [
                          for (final e in step.save.entries)
                            KeyValue('\$${e.key}', '${e.value}'),
                        ],
                      ),
                    ),
                  if (step.expect.isNotEmpty)
                    TitledCard(
                      title: 'Що має бути в результаті',
                      subtitle: 'JSON Pointer у результаті = значення',
                      child: KeyValueList(
                        items: [
                          for (final e in step.expect.entries)
                            KeyValue(e.key, prettyJson(e.value)),
                        ],
                      ),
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

/// What the recipe does, its norms and notes, how to read the templates
/// and what proves it.
class _About extends StatelessWidget {
  const _About({required this.guide});

  final ApiGuide guide;

  static Widget _list(List<String> lines) => SimpleTable(
    selectable: true,
    columns: const [SimpleColumn('')],
    rows: [
      for (final line in lines) [SimpleCell(line)],
    ],
  );

  @override
  Widget build(BuildContext context) {
    final g = guide;
    return ApiDocsReading(
      children: [
        if (g.summary.isNotEmpty)
          SelectableText(g.summary, semanticsLabel: g.summary),
        if (g.norms.isNotEmpty)
          TitledCard(
            title: 'Норми',
            icon: DsIcons.scales,
            child: _list(g.norms),
          ),
        if (g.notes.isNotEmpty)
          TitledCard(
            title: 'Примітки',
            icon: DsIcons.note,
            child: _list(g.notes),
          ),
        if (g.templates.isNotEmpty)
          TitledCard(
            title: 'Як читати шаблони параметрів',
            icon: DsIcons.braces,
            child: SelectableText(g.templates, semanticsLabel: g.templates),
          ),
        if (g.demo case final demo?)
          TitledCard(
            title: 'Демо-база',
            icon: DsIcons.stamp,
            subtitle: 'Рецепт виконується на демо-базі «$demo»',
            child: SelectableText(demo, semanticsLabel: demo),
          ),
      ],
    );
  }
}
