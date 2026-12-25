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
import '../../../core/ui/list_builder/list_builder.dart';
import '../../../shell/routes.dart';
import '../api_docs_api.dart';
import '../api_docs_frame/api_docs_frame.dart';
import '../api_docs_labels.dart';
import '../api_docs_parts.dart';
import '../api_docs_routes.dart';
import '../api_spec_view/api_spec_view.dart';

/// «Опис API» — the overview (`api.overview`): what the system is, its
/// concepts and conventions, the modules and namespaces, what to do on an
/// error and the first recipes. «Зберегти openrpc.json» (Ctrl+S) saves the
/// whole OpenRPC document of this build.
class ApiOverviewPage extends ConsumerWidget {
  const ApiOverviewPage({super.key, this.readOnly = false});

  /// What a token «Лише читання» may call (`?effect=NONE`): the page opens
  /// on «Модулі й простори», and a module opens with the methods that only
  /// read.
  final bool readOnly;

  static const fileName = 'openrpc.json';

  /// The file is saved even if the page has gone meanwhile.
  Future<String?> _saveOpenRpc(WidgetRef ref) async {
    final saver = ref.read(apiDocsFileSaverProvider);
    final document = await ref.read(apiDocsApiProvider).openRpcDocument();
    return saver(
      fileName,
      openRpcFileBytes(document),
      mimeType: 'application/json',
    );
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final overview = ref.watch(apiOverviewProvider);
    final system = overview.value?.system;
    return ActionHost(
      actions: [
        AppAction(
          id: 'saveOpenRpc',
          label: 'Зберегти $fileName',
          icon: DsIcons.download,
          shortcut: AppCommands.save,
          hint:
              'Повний документ OpenRPC цієї збірки (rpc.discover): усі '
              'методи, схеми й приклади одним файлом',
          run: () => _saveOpenRpc(ref),
        ),
      ],
      child: ApiDocsFrame(
        location: ApiDocsRoutes.root,
        title: 'Опис API',
        subtitle: system == null
            ? null
            : '${system.name} ${system.version} · JSON-RPC 2.0, OpenRPC '
                  '${system.openrpc}',
        parent: AppRoutes.section('admin'),
        parentLabel: 'До розділу «Адміністрування»',
        actions: const [ActionButtons()],
        child: AsyncView<ApiOverview>(
          value: overview,
          onRetry: () => ref.invalidate(apiOverviewProvider),
          data: (o) => _Overview(overview: o, readOnly: readOnly),
        ),
      ),
    );
  }
}

class _Overview extends StatelessWidget {
  const _Overview({required this.overview, required this.readOnly});

  final ApiOverview overview;
  final bool readOnly;

  @override
  Widget build(BuildContext context) {
    final o = overview;
    return SectionTabs(
      initialIndex: readOnly ? 1 : 0,
      tabs: [
        const AppTab('Про систему', key: Key('api-overview-tab-system')),
        AppTab(
          'Модулі й простори',
          key: const Key('api-overview-tab-modules'),
          count: o.modules.length + o.namespaces.length,
        ),
        AppTab(
          'Помилки',
          key: const Key('api-overview-tab-errors'),
          count: o.errors.length,
        ),
        AppTab(
          'Рецепти',
          key: const Key('api-overview-tab-guides'),
          count: o.guides.length,
        ),
        const AppTab(ApiSpecView.tabLabel, key: Key('api-overview-tab-spec')),
      ],
      children: [
        _System(overview: o, main: !readOnly),
        _Places(overview: o, readOnly: readOnly),
        _Errors(errors: o.errors),
        _Guides(guides: o.guides),
        const ApiSpecView(
          call: ApiCall.overview,
          what: 'Огляд API',
          note:
              'З цієї відповіді ШІ-агент або скрипт починає знайомство з '
              'API. Повний документ OpenRPC — кнопкою «Зберегти '
              'openrpc.json».',
        ),
      ],
    );
  }
}

/// What the system is, how to call it, where to start, its concepts and
/// conventions.
class _System extends StatelessWidget {
  const _System({required this.overview, this.main = true});

  final ApiOverview overview;

  /// The page opens here (not on «Модулі й простори»).
  final bool main;

  @override
  Widget build(BuildContext context) {
    final o = overview;
    final s = o.system;
    return ApiDocsReading(
      focusNode: main ? ApiDocsFrame.mainFocusOf(context) : null,
      children: [
        TitledCard(
          title: '${s.name} ${s.version}',
          icon: DsIcons.plug,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(s.summary),
              const SizedBox(height: DsSpace.lg),
              KeyValueList(
                items: [
                  KeyValue('Виклики', s.http),
                  KeyValue('Вхід', s.auth),
                  KeyValue('Специфікація', 'OpenRPC ${s.openrpc}'),
                  KeyValue(
                    'Відбиток опису',
                    o.apiHash,
                    key: const Key('api-hash'),
                  ),
                ],
              ),
            ],
          ),
        ),
        if (o.access case final a?) _Access(access: a),
        if (o.start.isNotEmpty)
          TitledCard(
            title: 'З чого почати',
            icon: DsIcons.flag,
            child: SimpleTable(
              selectable: true,
              columns: const [SimpleColumn('')],
              rows: [
                for (final line in o.start) [SimpleCell(line)],
              ],
            ),
          ),
        if (o.concepts.isNotEmpty)
          TitledCard(
            title: 'Поняття',
            icon: DsIcons.school,
            child: SimpleTable(
              selectable: true,
              columns: const [
                SimpleColumn('Поняття', width: IntrinsicColumnWidth()),
                SimpleColumn('Що це і з чого почати'),
              ],
              rows: [
                for (final c in o.concepts)
                  [SimpleCell(c.label, emphasis: true), SimpleCell(c.text)],
              ],
            ),
          ),
        if (o.conventions.isNotEmpty)
          TitledCard(
            title: 'Домовленості',
            icon: DsIcons.checks,
            child: SimpleTable(
              selectable: true,
              columns: const [
                SimpleColumn('Код', width: IntrinsicColumnWidth()),
                SimpleColumn('Правило'),
              ],
              rows: [
                for (final c in o.conventions)
                  [SimpleCell(c.code, code: true), SimpleCell(c.text)],
              ],
            ),
          ),
      ],
    );
  }
}

/// A module or a namespace in the list of the overview.
class _Place {
  const _Place({
    required this.code,
    required this.label,
    this.about = '',
    required this.module,
    required this.methods,
    required this.location,
  });

  final String code;

  /// The name: of a module («ПДВ»), of a namespace («Документи»).
  final String label;

  /// What a module does, apart from its name; empty for a namespace.
  final String about;
  final String module;
  final int methods;
  final String location;
}

class _Places extends StatelessWidget {
  const _Places({required this.overview, this.readOnly = false});

  final ApiOverview overview;

  /// The modules open with the methods that only read.
  final bool readOnly;

  @override
  Widget build(BuildContext context) {
    final places = [
      for (final m in overview.modules)
        _Place(
          code: m.code,
          label: m.label,
          about: m.summary == m.label ? '' : m.summary,
          module: m.code,
          methods: m.methods,
          location: ApiDocsRoutes.module(m.code, readOnly: readOnly),
        ),
      for (final n in overview.namespaces)
        _Place(
          code: '${n.code}.*',
          label: n.label,
          module: n.module,
          methods: n.methods,
          location: ApiDocsRoutes.namespace(n.code, readOnly: readOnly),
        ),
    ];
    final list = ListBuilder<_Place>(
      id: 'apiDocs.places',
      focusNode: readOnly ? ApiDocsFrame.mainFocusOf(context) : null,
      value: AsyncValue.data(places),
      rowKey: (p) => p.location,
      actions: (p) => [
        AppAction(
          id: 'open',
          label: 'Відкрити',
          shortcut: AppCommands.open,
          primary: true,
          enabled: p != null,
          run: () async {
            openApiDocs(context, p!.location);
            return null;
          },
        ),
      ],
      // Each column is as wide as its widest value and its whole header, so
      // module names and all headers are read in full without a mouse; what a
      // module does takes the rest. The last header stays clear of the «Таблиця
      // / Картки» switch in its corner.
      columns: [
        GridColumn(
          id: 'code',
          role: ColumnRole.code,
          label: 'Код',
          value: (p) => p.code,
        ),
        GridColumn(
          id: 'label',
          role: ColumnRole.code,
          label: 'Назва',
          value: (p) => p.label,
          card: RowCardPlace.title,
        ),
        // The first words of what a module does are read even where the table
        // scrolls sideways (1280): never narrower than them.
        GridColumn(
          id: 'about',
          role: ColumnRole.name,
          label: 'Що в ньому',
          value: (p) => p.about,
          sample: 'Довідники, документи, проведення',
        ),
        // There is no «Вид» column: the code shows whether it is a «Модуль» or
        // a «Простір методів» (a namespace ends with `.*`), as does the «Модулі
        // й простори» tab, so its 117 px go to «Що в ньому».
        GridColumn(
          id: 'methods',
          role: ColumnRole.amount,
          label: 'Методів',
          value: (p) => '${p.methods}',
        ),
        // The last one: a namespace names its module in its code too, so on a
        // laptop (1440) this column alone lies past the edge.
        GridColumn(
          id: 'module',
          role: ColumnRole.code,
          label: 'Модуль',
          value: (p) => p.module,
        ),
      ],
    );
    if (!readOnly) return list;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const NoticeBanner(
          key: Key('api-overview-read-only'),
          tone: StatusTone.info,
          strip: true,
          dense: true,
          text:
              'Токен «Лише читання» дозволяє методи, що нічого не змінюють '
              'у базі. Відкрийте модуль чи простір: його перелік методів '
              'уже відібрано «Лише читає».',
        ),
        Expanded(child: list),
      ],
    );
  }
}

class _Errors extends StatelessWidget {
  const _Errors({required this.errors});

  final List<ApiErrorHint> errors;

  @override
  Widget build(BuildContext context) => ListBuilder<ApiErrorHint>(
    id: 'apiDocs.errors',
    value: AsyncValue.data(errors),
    rowKey: (e) => e.key,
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
        value: (e) => '${e.code}',
      ),
      GridColumn(id: 'key', label: 'Випадок', value: (e) => e.key),
      GridColumn(
        id: 'next',
        label: 'Що робити далі',
        flex: 4,
        value: (e) => e.next,
      ),
    ],
  );
}

class _Guides extends StatelessWidget {
  const _Guides({required this.guides});

  final List<ApiGuideRef> guides;

  @override
  Widget build(BuildContext context) => ListBuilder<ApiGuideRef>(
    id: 'apiDocs.overviewGuides',
    value: AsyncValue.data(guides),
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
      AppAction(
        id: 'allGuides',
        label: 'Усі рецепти',
        run: () async {
          openApiDocs(context, ApiDocsRoutes.guidesPath);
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
      if (guides.any((g) => g.readOnly != null))
        GridColumn(
          id: 'readOnly',
          role: ColumnRole.code,
          label: 'Доступ',
          value: (g) => (g.readOnly ?? false) ? 'лише читає' : 'записує',
        ),
    ],
  );
}

/// Shows who is reading the description and what they do not see: the
/// description shows only what the user's roles open; the rest is marked «вам
/// недоступний» with the reason.
class _Access extends StatelessWidget {
  const _Access({required this.access});

  final ApiAccess access;

  @override
  Widget build(BuildContext context) {
    final a = access;
    return TitledCard(
      key: const Key('api-access'),
      title: 'Ваш доступ',
      icon: DsIcons.shield,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          const Text(
            'Опис показано для вас: модулі, методи й рецепти, яких ваші '
            'ролі не відкривають, сховано або позначено «вам недоступний» '
            'з причиною. Так само API бачить ШІ-агент з вашим токеном.',
          ),
          const SizedBox(height: DsSpace.lg),
          KeyValueList(
            items: [
              if (a.userName.isNotEmpty) KeyValue('Користувач', a.userName),
              KeyValue(
                'Ролі',
                a.roles.isEmpty ? 'ще не надано' : a.roles.join(', '),
              ),
              KeyValue('Вхід', accessTokenLabel(a.token)),
              if (a.hiddenSections.isNotEmpty)
                KeyValue(
                  'Розділи, яких ви не бачите',
                  a.hiddenSections.join(', '),
                  key: const Key('api-access-hidden'),
                ),
            ],
          ),
        ],
      ),
    );
  }
}
