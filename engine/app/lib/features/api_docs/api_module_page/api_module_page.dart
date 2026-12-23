import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/api_docs.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../api_docs_api.dart';
import '../api_docs_frame/api_docs_frame.dart';
import '../api_docs_labels.dart';
import '../api_docs_parts.dart';
import '../api_docs_routes.dart';
import '../api_model_list.dart';
import '../api_spec_view/api_spec_view.dart';

/// A module, module area or namespace (`api.module`): its methods with what
/// each does to the database and their marks, its namespaces, the types of its
/// model and its recipes.
class ApiModulePage extends ConsumerWidget {
  const ApiModulePage({super.key, required this.code, this.readOnly = false});

  /// The code of a module (`vat`), an area (`hr`) or a namespace
  /// (`ns.doc`).
  final String code;

  /// The list opens with the methods that only read (`?effect=NONE`).
  final bool readOnly;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final module = ref.watch(apiModuleProvider(code));
    final m = module.value;
    return ApiDocsFrame(
      location: ApiDocsRoutes.module(code),
      title: m == null || m.label.isEmpty ? code : m.label,
      subtitle: m == null ? null : _subtitleOf(m),
      child: AsyncView<ApiModule>(
        value: module,
        onRetry: () => ref.invalidate(apiModuleProvider(code)),
        data: (m) => _Module(code: code, module: m, readOnly: readOnly),
      ),
    );
  }
}

class _Module extends StatelessWidget {
  const _Module({
    required this.code,
    required this.module,
    required this.readOnly,
  });

  /// The code the page requested from `api.module`.
  final String code;
  final ApiModule module;
  final bool readOnly;

  @override
  Widget build(BuildContext context) {
    final m = module;
    final id = 'apiDocs.module';
    final tabs = <(AppTab, Widget)>[
      (
        AppTab(
          'Методи',
          key: const Key('api-module-tab-methods'),
          count: m.methods.length + m.clientMethods.length + m.refused.length,
        ),
        _Methods(module: m, readOnly: readOnly),
      ),
      if (m.namespaces.isNotEmpty)
        (
          AppTab(
            'Простори',
            key: const Key('api-module-tab-namespaces'),
            count: m.namespaces.length,
          ),
          _Namespaces(namespaces: m.namespaces),
        ),
      for (final kind in ApiModelKind.values)
        if (kind.of(m.model).isNotEmpty)
          (
            AppTab(
              kind.label,
              key: Key('api-module-tab-${kind.code}'),
              count: kind.of(m.model).length,
            ),
            ApiModelList(
              id: '$id.${kind.code}',
              kind: kind,
              items: kind.of(m.model),
            ),
          ),
      if (m.guides.isNotEmpty)
        (
          AppTab(
            'Рецепти',
            key: const Key('api-module-tab-guides'),
            count: m.guides.length,
          ),
          _Guides(guides: m.guides),
        ),
      (
        const AppTab(ApiSpecView.tabLabel, key: Key('api-module-tab-spec')),
        ApiSpecView(
          call: ApiCall.module(code),
          what: 'Специфікація модуля',
          note:
              'Так модуль бачить ШІ-агент або скрипт: методи з описами '
              'OpenRPC, модель і рецепти. Сторінку побудовано з цієї '
              'відповіді.',
        ),
      ),
    ];
    final sections = SectionTabs(
      tabs: [for (final t in tabs) t.$1],
      children: [for (final t in tabs) t.$2],
    );
    // For a module the user cannot see, the response has no methods or model,
    // so the page shows the reason rather than an empty page.
    final reason = m.unavailable;
    return LayoutBuilder(
      builder: (context, constraints) {
        // In a window wider than a phone, the page subtitle has one line: when
        // it truncates what the module does (the long line of `closing` at
        // 1280), the whole line is shown wrapped below it. In a phone window
        // `PageFrame` wraps the subtitle itself, so the line would appear
        // twice.
        final about =
            m.summary.isNotEmpty &&
            m.summary != m.label &&
            !DsBreakpoint.isCompactWindow(MediaQuery.sizeOf(context)) &&
            _subtitleIsCut(context, m, constraints.maxWidth);
        // Keeps the same widget structure whatever is above the tabs, so a
        // window resized past the width where the line appears keeps the open
        // tab.
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (about)
              Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: DsPage.gutter,
                  vertical: DsSpace.xs,
                ),
                child: Text(
                  m.summary,
                  key: const Key('api-module-summary'),
                  style: DsText.captionMuted(context),
                ),
              ),
            if (reason != null)
              NoticeBanner(
                key: const Key('api-module-unavailable'),
                tone: StatusTone.warning,
                icon: Icons.lock_outline,
                strip: true,
                text: unavailableText(reason),
              ),
            Expanded(
              key: const ValueKey('api-module-sections'),
              child: sections,
            ),
          ],
        );
      },
    );
  }
}

/// The page subtitle of [m]: its kind and code, the number of its methods and
/// what it does.
String _subtitleOf(ApiModule m) => [
  '${moduleKindLabel(m.kind)} ${m.code}',
  methodsCount(m.methods.length + m.clientMethods.length + m.refused.length),
  if (m.summary.isNotEmpty && m.summary != m.label) m.summary,
].join(' · ');

/// Whether the one-line subtitle of the page of [m] is truncated on a page
/// [width] wide, given the space beside «Назад», within the paddings of the
/// title bar (`PageFrame`), with a margin for the rounding.
bool _subtitleIsCut(BuildContext context, ApiModule m, double width) {
  final painter = TextPainter(
    text: TextSpan(
      text: _subtitleOf(m),
      style: DefaultTextStyle.of(context).style.merge(DsText.caption(context)),
    ),
    textDirection: Directionality.of(context),
    textScaler: MediaQuery.textScalerOf(context),
    maxLines: 1,
  )..layout();
  final room =
      width -
      DsPage.titleBarPadding.horizontal -
      DsSize.control -
      DsSpace.md -
      DsSpace.sm;
  final cut = painter.width > room;
  painter.dispose();
  return cut;
}

/// Which methods the list shows, by their effect on the database.
sealed class _EffectFilter {
  const _EffectFilter();

  String get label;

  bool accepts(ApiMethodBrief method);
}

class _AllMethods extends _EffectFilter {
  const _AllMethods();

  @override
  String get label => 'Усі методи';

  @override
  bool accepts(ApiMethodBrief method) => true;
}

class _Writing extends _EffectFilter {
  const _Writing();

  @override
  String get label => 'Записує (будь-що)';

  @override
  bool accepts(ApiMethodBrief method) => method.effect?.writes ?? false;
}

class _Confirm extends _EffectFilter {
  const _Confirm();

  @override
  String get label => 'За згодою людини';

  @override
  bool accepts(ApiMethodBrief method) => method.confirm || method.irreversible;
}

class _Irreversible extends _EffectFilter {
  const _Irreversible();

  @override
  String get label => 'Незворотні';

  @override
  bool accepts(ApiMethodBrief method) => method.irreversible;
}

class _Unavailable extends _EffectFilter {
  const _Unavailable();

  @override
  String get label => 'Недоступні вам';

  @override
  bool accepts(ApiMethodBrief method) => method.unavailable != null;
}

class _OneEffect extends _EffectFilter {
  const _OneEffect(this.effect);

  final ApiEffect effect;

  @override
  String get label => switch (effect) {
    ApiEffect.none => 'Лише читає',
    _ => 'Ефект: ${effectLabel(effect)}',
  };

  @override
  bool accepts(ApiMethodBrief method) => method.effect == effect;

  @override
  bool operator ==(Object other) =>
      other is _OneEffect && other.effect == effect;

  @override
  int get hashCode => effect.hashCode;
}

/// The methods of a module: a filter by effect and a sortable table; Enter
/// opens the method page, Ctrl+C copies its name.
class _Methods extends ConsumerStatefulWidget {
  const _Methods({required this.module, this.readOnly = false});

  final ApiModule module;

  /// Opens with the filter «Лише читає».
  final bool readOnly;

  @override
  ConsumerState<_Methods> createState() => _MethodsState();
}

class _MethodsState extends ConsumerState<_Methods> {
  late _EffectFilter _filter = widget.readOnly
      ? const _OneEffect(ApiEffect.none)
      : const _AllMethods();

  /// The methods for everyone, then the plumbing of the interface: the
  /// server only names those, so they have no description here.
  late final List<ApiMethodBrief> _all = [
    ...widget.module.methods,
    for (final name in widget.module.clientMethods)
      ApiMethodBrief(name: name, audience: ApiAudience.client),
    // Lists the methods the user can see but not call, each with the reason;
    // the description is on the method page.
    ...widget.module.refused,
  ];

  List<_EffectFilter> get _filters {
    final effects = {for (final m in _all) ?m.effect};
    return [
      const _AllMethods(),
      const _OneEffect(ApiEffect.none),
      const _Writing(),
      for (final e in ApiEffect.values)
        if (e.writes && effects.contains(e)) _OneEffect(e),
      if (_all.any((m) => m.confirm)) const _Confirm(),
      if (_all.any((m) => m.irreversible)) const _Irreversible(),
      if (_all.any((m) => m.unavailable != null)) const _Unavailable(),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final module = widget.module;
    List<ApiMark> marks(ApiMethodBrief m) => marksOf(m);
    final rows = [
      for (final m in _all)
        if (_filter.accepts(m)) m,
    ];
    final refused = module.refused.length;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (refused > 0)
          NoticeBanner(
            key: const Key('api-module-refused'),
            tone: StatusTone.info,
            icon: Icons.lock_outline,
            strip: true,
            dense: true,
            text:
                'Вам доступно ${module.methods.length} з '
                '${module.methods.length + refused}: позначка «вам '
                'недоступний» — у рядку, причина — у її підказці й на '
                'сторінці методу.',
          ),
        if (module.fullByNamespace)
          const NoticeBanner(
            key: Key('api-module-by-namespace'),
            tone: StatusTone.info,
            strip: true,
            dense: true,
            text:
                'Модуль великий: повні описи його методів сервер віддає за '
                'просторами. Позначки «бета» видно на сторінках просторів '
                '(вкладка «Простори»).',
          ),
        Expanded(
          child: ListBuilder<ApiMethodBrief>(
            id: 'apiDocs.methods',
            focusNode: ApiDocsFrame.mainFocusOf(context),
            value: AsyncValue.data(rows),
            rowKey: (m) => m.name,
            emptyText: 'Немає методів з таким ефектом',
            filters: SizedBox(
              width: DsForm.track * DsForm.spanM,
              child: DsDropdownField<_EffectFilter>(
                key: const Key('api-methods-effect'),
                label: 'Показати',
                value: _filter,
                items: [
                  for (final f in _filters)
                    DropdownMenuItem(value: f, child: Text(f.label)),
                ],
                onChanged: (f) =>
                    setState(() => _filter = f ?? const _AllMethods()),
              ),
            ),
            actions: (m) => [
              AppAction(
                id: 'open',
                label: 'Відкрити',
                shortcut: AppCommands.open,
                primary: true,
                enabled: m != null,
                run: () async {
                  openApiDocs(context, ApiDocsRoutes.method(m!.name));
                  return null;
                },
              ),
              AppAction(
                id: 'copyName',
                label: 'Скопіювати назву',
                shortcut: copyShortcut,
                enabled: m != null,
                run: () async {
                  await copyApiText(context, m!.name, 'Скопійовано: ${m.name}');
                  return null;
                },
              ),
            ],
            columns: [
              GridColumn(
                id: 'name',
                label: 'Метод',
                flex: 3,
                value: (m) => m.name,
              ),
              GridColumn(
                id: 'summary',
                label: 'Що робить',
                flex: 5,
                value: (m) => m.summary,
              ),
              GridColumn(
                id: 'kind',
                label: 'Вид',
                value: (m) => m.kind == null && m.summary.isEmpty
                    ? ''
                    : kindWithSpeed(m.kind, m.speed),
                tooltip: (m) => [
                  kindHint(m.kind),
                  if (m.speed case final speed?
                      when m.kind == ApiMethodKind.query)
                    speedHint(speed),
                ].join(' '),
              ),
              GridColumn(
                id: 'effect',
                label: 'Ефект',
                value: (m) => m.effect == null && m.summary.isEmpty
                    ? ''
                    : effectLabel(m.effect),
                tooltip: (m) => effectHint(m.effect),
              ),
              GridColumn(
                id: 'marks',
                label: 'Позначки',
                flex: 3,
                value: (m) => marks(m).map((k) => k.label).join(', '),
                tooltip: (m) => switch (m.unavailable) {
                  final reason? => unavailableText(reason),
                  null => '',
                },
                builder: (context, m) => Row(
                  children: [
                    for (final (i, mark) in marks(m).indexed) ...[
                      if (i > 0) const SizedBox(width: DsSpace.xs),
                      Flexible(
                        child: StatusPill(
                          tone: mark.tone,
                          label: mark.label,
                          tooltip: mark == ApiMark.unavailable
                              ? unavailableText(m.unavailable ?? '')
                              : null,
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _Namespaces extends StatelessWidget {
  const _Namespaces({required this.namespaces});

  final List<ApiNamespaceSummary> namespaces;

  @override
  Widget build(BuildContext context) => ListBuilder<ApiNamespaceSummary>(
    id: 'apiDocs.namespaces',
    value: AsyncValue.data(namespaces),
    rowKey: (n) => n.code,
    actions: (n) => [
      AppAction(
        id: 'open',
        label: 'Відкрити',
        shortcut: AppCommands.open,
        primary: true,
        enabled: n != null,
        run: () async {
          openApiDocs(context, ApiDocsRoutes.namespace(n!.code));
          return null;
        },
      ),
    ],
    columns: [
      GridColumn(
        id: 'code',
        role: ColumnRole.code,
        label: 'Простір',
        value: (n) => '${n.code}.*',
      ),
      GridColumn(
        id: 'label',
        label: 'Що в ньому',
        flex: 4,
        value: (n) => n.label,
      ),
      GridColumn(
        id: 'methods',
        role: ColumnRole.amount,
        label: 'Методів',
        value: (n) => '${n.methods}',
      ),
    ],
  );
}

/// The recipes of the module. `api.module` names them without saying whether
/// they only read, so the mark comes from the `api.guide` list (kept by its
/// `etag`, so a second visit costs nothing).
class _Guides extends ConsumerWidget {
  const _Guides({required this.guides});

  final List<ApiGuideRef> guides;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final listed = ref.watch(apiGuidesProvider).value?.items;
    final readOnly = <String, bool>{
      for (final g in listed ?? const <ApiGuideBrief>[]) g.topic: ?g.readOnly,
    };
    bool? readOnlyOf(ApiGuideRef g) => g.readOnly ?? readOnly[g.topic];
    return _guides(context, readOnlyOf);
  }

  Widget _guides(
    BuildContext context,
    bool? Function(ApiGuideRef) readOnlyOf,
  ) => ListBuilder<ApiGuideRef>(
    id: 'apiDocs.moduleGuides',
    value: AsyncValue.data(guides),
    rowKey: (g) => g.topic,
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
        flex: 3,
        value: (g) => g.label,
      ),
      GridColumn(id: 'topic', label: 'Рецепт', flex: 2, value: (g) => g.topic),
      if (guides.any((g) => readOnlyOf(g) != null || g.unavailable != null))
        GridColumn(
          id: 'unavailable',
          role: ColumnRole.code,
          label: 'Доступ',
          value: (g) => g.unavailable != null
              ? 'вам недоступний'
              : switch (readOnlyOf(g)) {
                  true => 'лише читає',
                  false => 'записує',
                  null => '',
                },
          tooltip: (g) => switch (g.unavailable) {
            final reason? => unavailableText(reason),
            null => '',
          },
        ),
    ],
  );
}
