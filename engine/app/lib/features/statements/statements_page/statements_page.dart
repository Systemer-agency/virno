import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/models/org_profile.dart';
import '../../../core/server_permits.dart';
import '../../../core/session.dart';
import '../../../core/ui/unsaved_guard/unsaved_guard.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/fields/field_editor/field_editor.dart';
import '../../../core/ui/form_builder/form_builder.dart';
import '../../../core/ui/form_dialog/form_dialog.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/tab_order.dart';
import '../../../core/ui/unload_guard.dart';
import '../../../core/validation/validation_errors.dart';
import '../../closing/diagnostic_view.dart';
import '../../help/help_link.dart';
import '../statements_api.dart';
import '../statements_models.dart';
import '../../../core/format/plural.dart';

part 'statements_category_tab.dart';
part 'statements_comparatives_tab.dart';
part 'statements_history_tab.dart';
part 'statements_package_tab.dart';
part 'statements_rounding_tab.dart';

/// Picks the XML of the statements filed for the previous year. Overridden
/// in tests.
typedef StatementsXmlPicker =
    Future<({String name, Uint8List bytes})?> Function();

Future<({String name, Uint8List bytes})?> pickStatementsXml() async {
  final file = await openFile(
    acceptedTypeGroups: const [
      XTypeGroup(
        label: 'Фінансова звітність, XML (J09…)',
        extensions: ['xml', 'XML'],
      ),
      XTypeGroup(label: 'Усі файли'),
    ],
    confirmButtonText: 'Відкрити',
  );
  if (file == null) return null;
  return (name: file.name, bytes: await file.readAsBytes());
}

final statementsXmlPickerProvider = Provider<StatementsXmlPicker>(
  (ref) => pickStatementsXml,
);

/// Tabs of «Фінансова звітність».
enum StatementsTab {
  package('Комплект і затвердження'),
  comparatives('Порівняльні показники'),
  rounding('Коригування округлення'),
  category('Категорія підприємства'),
  history('Історія затверджень');

  const StatementsTab(this.label);

  final String label;

  static StatementsTab parse(String? wire) =>
      values.where((t) => t.name == wire).firstOrNull ?? package;
}

/// «Звітність → Фінансова звітність»: the period's set of forms with the
/// control relations, what blocks approval, the approval itself and the history
/// of snapshots; the comparatives of an enterprise without history in the
/// program (ручне введення та імпорт XML J09), manual ±1 rounding corrections
/// and the enterprise category (Закон № 996-XIV ст. 2, 11, 13).
class StatementsPage extends ConsumerStatefulWidget {
  const StatementsPage({
    super.key,
    this.initialTab,
    this.initialTo,
    this.leaveKey,
  });

  final StatementsTab? initialTab;

  /// End of the reporting period (`?to=2026-12-31`).
  final String? initialTo;

  /// `pageKey` of the route: the comparatives not saved ask before leaving.
  final LocalKey? leaveKey;

  @override
  ConsumerState<StatementsPage> createState() => _StatementsPageState();
}

class _StatementsPageState extends ConsumerState<StatementsPage> {
  String? _to;

  /// The comparatives typed but not saved: the page keeps them across the tabs
  /// and the forms and asks before it closes.
  final _draft = ComparativesDraft();
  final _unloadGuard = UnloadGuard();
  final _leaveQuestion = LeaveQuestion();

  @override
  void initState() {
    super.initState();
    _draft.addListener(_onDraft);
    if (widget.leaveKey case final key?) LeaveGuards.register(key, _onLeave);
  }

  @override
  void dispose() {
    if (widget.leaveKey case final key?) {
      LeaveGuards.unregister(key, _onLeave);
    }
    _draft
      ..removeListener(_onDraft)
      ..dispose();
    _unloadGuard.dispose();
    super.dispose();
  }

  void _onDraft() => _unloadGuard.active = _draft.dirty;

  FutureOr<bool> _onLeave() {
    if (!_draft.dirty) return true;
    return _leaveQuestion.ask(_askLeave);
  }

  Future<bool> _askLeave() async {
    final save = _draft.save;
    final choice = await showUnsavedChangesDialog(
      context,
      title: 'Закрити фінансову звітність?',
      message:
          'Порівняльні показники змінено і не записано. Якщо закрити без '
          'запису, їх буде втрачено.',
      canSave: save != null,
      keyPrefix: 'comparatives-unsaved',
    );
    if (!mounted) return false;
    switch (choice) {
      case UnsavedChoice.discard:
        _draft.drop();
        return true;
      case UnsavedChoice.save:
        return save != null && await save() && !_draft.dirty;
      case null:
        return false;
    }
  }

  @override
  Widget build(BuildContext context) {
    final org = ref.watch(activeOrganizationProvider);
    final working = ref.watch(workingPeriodProvider);
    final to = _to ?? widget.initialTo ?? defaultStatementsEnd(working);
    const topic = PageHelpTopic('statements');
    return HelpTopicScope(
      topic: topic,
      // Ctrl+Shift+F5 asks the server again, as on every page.
      child: ActionHost(
        actions: [
          AppAction(
            id: 'refresh',
            label: 'Оновити',
            shortcut: AppCommands.refresh,
            run: () async {
              ref
                ..invalidate(statementsPackageProvider)
                ..invalidate(statementRunsProvider)
                ..invalidate(comparativesProvider);
              return null;
            },
          ),
        ],
        // The page holds focus when it opens: its keys work at once, and Tab
        // goes on into the tabs and the forms.
        child: Focus(
          autofocus: true,
          child: PageFrame(
            title: 'Фінансова звітність',
            subtitle: '${org.value?.name ?? ''} • ${statementPeriodLabel(to)}',
            actions: [
              // `action:statements-period`: the driver and a screen reader
              // find the button by its node
              withSemanticsId(
                'action:statements-period',
                _PeriodPicker(
                  year: working.year,
                  value: to,
                  onChanged: (v) => setState(() => _to = v),
                ),
              ),
              const HelpTopicButton(topic: topic, section: 'reporting'),
              // «⋮»: «Оновити» (Ctrl+Shift+F5) for a finger
              const ActionMoreButton(),
            ],
            child: AsyncView(
              value: org,
              onRetry: () => ref.invalidate(organizationsProvider),
              data: (o) {
                if (o?.id == null) {
                  return const EmptyState(
                    icon: Icons.domain_disabled_outlined,
                    message: 'Немає організацій. Створіть організацію.',
                  );
                }
                if (OrgProfile.of(o).isFop) {
                  return const EmptyState(
                    icon: Icons.info_outline,
                    message:
                        'Фізична особа — підприємець фінансової звітності не '
                        'складає (Закон № 996-XIV, ст. 2).',
                  );
                }
                return _StatementsBody(
                  org: o!.id!,
                  to: to,
                  initialTab: widget.initialTab ?? StatementsTab.package,
                  draft: _draft,
                );
              },
            ),
          ),
        ),
      ),
    );
  }
}

class _PeriodPicker extends StatelessWidget {
  const _PeriodPicker({
    required this.year,
    required this.value,
    required this.onChanged,
  });

  final int year;
  final String value;
  final ValueChanged<String> onChanged;

  @override
  Widget build(BuildContext context) {
    final options = [
      ...statementPeriodEnds(year - 1),
      ...statementPeriodEnds(year),
    ];
    if (!options.any((o) => o.to == value)) {
      options.add((to: value, label: statementPeriodLabel(value)));
    }
    return PopupMenuButton<String>(
      key: const Key('statements-period'),
      tooltip: 'Звітний період',
      onSelected: onChanged,
      // The menu opens on the period shown, highlighted, and the arrows move on
      // from it, in a browser too.
      itemBuilder: (context) => [
        ArrowMenu(
          initialValue: value,
          entries: [
            for (final o in options)
              PopupMenuItem(
                key: Key('statements-period-${o.to}'),
                value: o.to,
                child: Text(o.label),
              ),
          ],
        ),
      ],
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            const Icon(Icons.date_range_outlined, size: 18),
            const SizedBox(width: 4),
            Text('Період: ${statementPeriodLabel(value)}'),
            const Icon(Icons.arrow_drop_down, size: 18),
          ],
        ),
      ),
    );
  }
}

class _StatementsBody extends StatelessWidget {
  const _StatementsBody({
    required this.org,
    required this.to,
    required this.initialTab,
    required this.draft,
  });

  final String org;
  final String to;
  final StatementsTab initialTab;
  final ComparativesDraft draft;

  @override
  Widget build(BuildContext context) {
    // The package is counted for the tabs that show it alone: «Категорія
    // підприємства» waited for the whole of it.
    Widget ofPackage(Widget Function(StatementsPackage p) data) =>
        _OfPackage(org: org, to: to, data: data);
    final year = DateTime.parse(to).year;
    return AppTabController(
      length: StatementsTab.values.length,
      initialIndex: initialTab.index,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AppTabBar(
            tabs: [
              for (final t in StatementsTab.values)
                AppTab(t.label, key: Key('statements-tab-${t.name}')),
            ],
          ),
          Expanded(
            child: AppTabView(
              children: [
                ofPackage((p) => _PackageTab(org: org, package: p)),
                ofPackage(
                  (p) => _ComparativesTab(org: org, package: p, draft: draft),
                ),
                ofPackage((p) => _RoundingTab(org: org, package: p)),
                _CategoryTab(org: org, year: year),
                _HistoryTab(org: org, year: year),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// A tab of the statements package of [org] as of [to]: its forms are computed
/// from every entry of the year, which takes seconds on a full database, so the
/// loading indicator says so.
class _OfPackage extends ConsumerWidget {
  const _OfPackage({required this.org, required this.to, required this.data});

  final String org;
  final String to;
  final Widget Function(StatementsPackage p) data;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final package = statementsPackageProvider((org: org, to: to));
    return AsyncView<StatementsPackage>(
      value: ref.watch(package),
      onRetry: () => ref.invalidate(package),
      loadingLabel: 'Рахуємо форми фінансової звітності за проводками періоду',
      data: data,
    );
  }
}

/// The session's providers, taken before an action's async gap: the package and
/// the runs are cached beyond the page (no autoDispose), so what an action
/// changed on the server is re-read even if the tab was closed while the server
/// was responding.
ProviderContainer _session(BuildContext context) =>
    ProviderScope.containerOf(context, listen: false);

/// Re-reads the package of [org] to [to] after an action has changed it.
void _refreshPackage(ProviderContainer session, String org, String to) {
  session.invalidate(statementsPackageProvider((org: org, to: to)));
}

String _amount(String? v) => v == null || v.isEmpty ? '' : Fmt.amount(v);

/// Least width of the column «Стаття» of a statement table.
const _articleMinWidth = 200.0;

/// A statement [table] with columns [fixed] wide beside «Стаття». In a window
/// narrower than they and the article need (a phone), the table keeps that
/// width and scrolls sideways instead of leaving the article one letter per
/// line.
Widget _statementTable(SimpleTable table, {required double fixed}) =>
    LayoutBuilder(
      builder: (context, box) {
        final least = fixed + _articleMinWidth;
        if (!box.maxWidth.isFinite || box.maxWidth >= least) return table;
        return SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: SizedBox(width: least, child: table),
        );
      },
    );
