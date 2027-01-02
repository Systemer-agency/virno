import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../../core/format/decimal.dart';
import '../../../../core/format/formatters.dart';
import '../../../../core/format/period.dart';
import '../../../../core/models/models.dart';
import '../../../../core/providers.dart';
import '../../../../core/reload_on_changes.dart';
import '../../../../core/ui/app_dialog/app_dialog.dart';
import '../../../../core/ui/async_view/async_view.dart';
import '../../../../core/ui/actions/action_host/action_host.dart';
import '../../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../../core/ui/actions/app_action.dart';
import '../../../../core/ui/actions/app_commands.dart';
import '../../../../core/ui/actions/entry_menu_button/entry_menu_button.dart';
import '../../../../core/ui/actions/push_page.dart';
import '../../../../core/ui/catalog_columns.dart' show roleOfField;
import '../../../../core/ui/column_policy.dart';
import '../../../../core/ui/data_display.dart';
import '../../../../core/ui/dense_table/dense_table.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/error_view/error_view.dart';
import '../../../../core/ui/tree_table/tree_table.dart';
import '../../../../core/ui/overflow_text/overflow_text.dart';
import '../../../../shell/routes.dart';
import '../../../attachments/attachments_api.dart';
import '../../../attachments/attachments_panel/attachments_panel.dart';
import '../../../history/compare_dialog/compare_dialog.dart';
import '../../../history/diff_view.dart';
import '../../../history/history_api.dart';
import '../../../history/version_history_table.dart';
import '../../../../core/modules/active_modules.dart';
import '../../document_slots.dart';
import '../../document_status.dart';
import '../../document_totals.dart';
import 'related_rows.dart';

/// Request key for panel data: document id plus the editor revision, so that
/// panels reload after save/post/unpost.
typedef PanelKey = ({String id, int revision});

final docMovementsProvider = FutureProvider.autoDispose
    .family<DocMovements, PanelKey>(
      (ref, key) => ref.watch(apiProvider).docMovements(key.id),
    );

final docRelatedProvider = FutureProvider.autoDispose
    .family<RelatedForest, PanelKey>((ref, key) {
      // A related document opened from the tree and posted, one made on the
      // basis of this one: its state and its row are here on the way back.
      reloadOnChanges(ref, (c) => c.isDocument);
      return ref.watch(apiProvider).docRelated(key.id);
    });

/// A page of «ще N…» of «Пов'язані документи»: the documents of [group]
/// under the document [node] after the first [offset] ones.
typedef RelatedPageKey = ({
  PanelKey panel,
  String node,
  RelatedGroup group,
  int offset,
});

/// The next documents of a group cut by the server (`links.group.list`);
/// read again with the tree they belong to.
final docRelatedPageProvider = FutureProvider.autoDispose
    .family<RelatedPage, RelatedPageKey>((ref, key) async {
      await ref.watch(docRelatedProvider(key.panel).future);
      return ref
          .watch(apiProvider)
          .docRelatedExpand(
            key.panel.id,
            node: key.node,
            group: key.group,
            offset: key.offset,
          );
    });

final docVersionsProvider = FutureProvider.autoDispose
    .family<List<DocVersion>, PanelKey>(
      (ref, key) => ref.watch(apiProvider).docVersions(key.id),
    );

/// Tabs of the bottom panel of a document form. A register tab is the code
/// of the register (`stock`); the value is kept per document type in
/// `ui.prefs` (`docForm.panelTab.<docType>`).
abstract final class PanelTabs {
  /// «Дт/Кт»: the GL entries of the document.
  static const gl = 'gl';
  static const related = 'related';
  static const versions = 'versions';

  /// «Файли»: the files of the document and of its contract.
  static const files = 'files';
}

/// The document as the form has it, for the bottom panel.
@immutable
class PanelDoc {
  const PanelDoc({
    required this.type,
    required this.org,
    required this.date,
    this.id,
    this.isNew = false,
    this.posted = false,
    this.postable = true,
    this.dirty = false,
    this.revision = 0,
    this.version = 0,
    this.deletionMark = false,
    this.files = false,
  });

  /// Panel data of the form's current document.
  factory PanelDoc.of(
    Document doc,
    DocumentTypeMeta meta, {
    bool dirty = false,
    int revision = 0,
  }) => PanelDoc(
    type: doc.type,
    org: doc.org,
    date: doc.date,
    id: doc.id,
    isNew: doc.isNew,
    posted: doc.isPosted,
    postable: meta.postable,
    dirty: dirty,
    revision: revision,
    version: doc.version,
    deletionMark: doc.deletionMark,
    files: meta.attachments != null && !meta.system,
  );

  final String type;
  final String org;

  /// `YYYY-MM-DD`: the drill-down opens the reports for its month.
  final String date;
  final String? id;
  final bool isNew;
  final bool posted;
  final bool postable;

  /// The form has unsaved changes.
  final bool dirty;
  final int revision;

  /// The version the form holds (restoring checks it).
  final int version;
  final bool deletionMark;

  /// The type keeps files: the tab «Файли» (`attachments` of the type).
  final bool files;

  /// Key of the stored panel data; `null` for a document not saved yet.
  PanelKey? get key =>
      isNew || id == null ? null : (id: id!, revision: revision);

  /// Only a posted document has movements: no request for the others.
  PanelKey? get movementsKey => posted ? key : null;
}

/// The names of the tab of documents linked «на підставі»: the tab is
/// «Пов'язані документи», and its hint and the «⋮» entry are «Структура
/// підпорядкованості», as BAS calls it.
abstract final class RelatedTab {
  static const label = "Пов'язані документи";
  static const tooltip = 'Структура підпорядкованості';
}

/// Tab of the bottom panel: [id] as in [PanelTabs] or a register code.
@immutable
class PanelTab {
  const PanelTab(this.id, this.label, {this.count, this.tooltip});

  final String id;
  final String label;
  final int? count;

  /// What the tab is; shown on hover.
  final String? tooltip;

  String get text => count == null ? label : '$label ($count)';
}

/// The tabs for [doc] with the loaded movements [m] (`null` while loading or
/// without movements): «Дт/Кт», the registers the document moved, «Файли» for a
/// type that keeps files ([files], [fileCount] of them), «Пов'язані документи»
/// (the subordination structure) and «Версії».
List<PanelTab> panelTabs(
  DocMovements? m, {
  bool files = false,
  int? fileCount,
}) => [
  PanelTab(PanelTabs.gl, 'Дт/Кт', count: m?.gl.length),
  for (final r in m?.registers ?? const <RegisterMovements>[])
    if (r.rows.isNotEmpty) PanelTab(r.register, r.label, count: r.rows.length),
  if (files) PanelTab(PanelTabs.files, 'Файли', count: fileCount),
  const PanelTab(
    PanelTabs.related,
    RelatedTab.label,
    tooltip: RelatedTab.tooltip,
  ),
  const PanelTab(PanelTabs.versions, 'Версії'),
];

/// The tab to show: the stored [wanted] one when this document has it, else
/// «Дт/Кт»; a posted document without GL entries but with register
/// movements (personnel documents) opens on its first register.
String effectivePanelTab(
  String? wanted,
  DocMovements? m, {
  bool files = false,
}) {
  final tabs = panelTabs(m, files: files);
  final w = wanted ?? PanelTabs.gl;
  if (w != PanelTabs.gl && tabs.any((t) => t.id == w)) return w;
  if (m != null && m.gl.isEmpty) {
    for (final r in m.registers) {
      if (r.rows.isNotEmpty) return r.register;
    }
  }
  return PanelTabs.gl;
}

AsyncValue<DocMovements>? _movements(WidgetRef ref, PanelDoc doc) {
  final key = doc.movementsKey;
  return key == null ? null : ref.watch(docMovementsProvider(key));
}

/// Header of the bottom panel (32 px, visible also when it is collapsed):
/// one line of tabs, the totals of the entries and the panel buttons.
class PostingsHeader extends ConsumerWidget {
  const PostingsHeader({
    super.key,
    required this.doc,
    required this.tab,
    required this.onTab,
    required this.collapsed,
    required this.onToggleCollapsed,
  });

  final PanelDoc doc;

  /// The selected tab as stored ([effectivePanelTab] picks the shown one).
  final String? tab;
  final ValueChanged<String> onTab;
  final bool collapsed;
  final VoidCallback onToggleCollapsed;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final sheet = DsSheetGround.themeOf(context);
    final scheme = sheet.colorScheme;
    final m = _movements(ref, doc)?.value;
    final key = doc.key;
    final fileCount = doc.files && key != null
        ? ref.watch(attachmentListProvider(key.id)).value?.items.length
        : null;
    final tabs = panelTabs(m, files: doc.files, fileCount: fileCount);
    final current = effectivePanelTab(tab, m, files: doc.files);
    // A phone: the tabs keep the width, the sum is on the tab «Проводки».
    final glTotal = m?.glTotal;
    final summary =
        m == null ||
            m.gl.isEmpty ||
            DsBreakpoint.isPhone(MediaQuery.sizeOf(context).width)
        ? null
        : [
            'Проводок: ${m.gl.length}',
            if (glTotal != null) 'Сума: ${Fmt.amount(glTotal.amount)}',
          ].join(' · ');
    final selected = collapsed ? null : tabs.indexWhere((t) => t.id == current);
    // The head of the white sheet the postings are on.
    return Material(
      key: const Key('postings-header'),
      color: scheme.surface,
      borderRadius: BorderRadius.vertical(
        top: Radius.circular(DsShape.ofTheme(sheet).radiusCard),
      ),
      clipBehavior: Clip.antiAlias,
      child: DsSheetGround(
        child: AppTabBar(
          dense: true,
          leading: Padding(
            padding: const EdgeInsetsDirectional.only(
              start: DsSpace.md,
              end: DsSpace.xs,
            ),
            child: Icon(
              DsIcons.bank,
              size: DsSize.iconSm,
              color: scheme.onSurfaceVariant,
            ),
          ),
          tabs: [
            for (final t in tabs)
              AppTab(t.text, key: Key(_tabKey(t.id)), tooltip: t.tooltip),
          ],
          selected: selected == null || selected < 0 ? null : selected,
          onSelected: (i) => onTab(tabs[i].id),
          trailing: [
            if (summary != null)
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                child: Text(
                  summary,
                  key: const Key('postings-summary'),
                  style: TextStyle(
                    color: scheme.onSurfaceVariant,
                    fontFeatures: DsFont.tabularFigures,
                  ),
                ),
              ),
            if (doc.key case final key? when doc.posted)
              ToolbarIconButton(
                key: const Key('postings-window'),
                tooltip: 'Результат проведення у вікні',
                dense: true,
                onPressed: () => context.push(
                  AppRoutes.report(
                    'document_movements',
                    params: {'id': key.id},
                    run: true,
                  ),
                ),
                icon: DsIcons.open,
              ),
            ToolbarIconButton(
              key: const Key('postings-toggle'),
              tooltip: withHostKey(
                context,
                collapsed ? 'Розгорнути панель' : 'Згорнути панель',
                const PrimaryActivator(LogicalKeyboardKey.keyD, shift: true),
              ),
              dense: true,
              onPressed: onToggleCollapsed,
              icon: collapsed ? DsIcons.chevronUp : DsIcons.chevronDown,
            ),
          ],
        ),
      ),
    );
  }

  static String _tabKey(String id) => switch (id) {
    PanelTabs.gl => 'panel-gl',
    PanelTabs.related => 'panel-related',
    PanelTabs.versions => 'panel-versions',
    PanelTabs.files => 'panel-files',
    _ => 'panel-reg-$id',
  };
}

/// Content of the bottom panel of a document form: GL entries, register
/// movements, linked documents or versions, with their empty states.
class DocumentPanels extends ConsumerWidget {
  const DocumentPanels({
    super.key,
    required this.doc,
    required this.tab,
    this.onPost,
    this.postKey = AppCommands.submitAndStay,
    this.onEscape,
    this.focusNode,
    this.onRestored,
    this.onSave,
    this.basedOnEntries,
  });

  final PanelDoc doc;

  /// The kinds of «Ввести на підставі» for «Створити на підставі…» of the
  /// empty «Пов'язані документи».
  final BasedOnEntries? basedOnEntries;

  /// Saves the document and returns its id (`null` if not saved); used by
  /// «Записати й додати файл» of a new document.
  final Future<String?> Function()? onSave;

  /// «Відновити цю версію…» succeeded: the form shows the returned
  /// document. Without it the form reloads on its change in the feed
  /// (`changes.since`).
  final ValueChanged<Document>? onRestored;

  /// Focus node of the table shown in the panel (Ctrl+Shift+D moves the
  /// focus there).
  final FocusNode? focusNode;

  /// The selected tab as stored ([effectivePanelTab] picks the shown one).
  final String? tab;

  /// «Провести» of a saved draft; the form stays open to show the postings.
  /// `null` hides the button.
  final VoidCallback? onPost;

  /// The key of [onPost], shown beside the button: Ctrl+Shift+Enter, or
  /// Ctrl+Enter with «Після проведення лишатися в документі».
  final SingleActivator postKey;

  /// Esc inside the panel: the form moves the focus back to its table.
  final VoidCallback? onEscape;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final movements = _movements(ref, doc);
    final current = effectivePanelTab(tab, movements?.value, files: doc.files);
    // The tab's position on the [PostingsHeader] strip.
    final place = panelTabs(
      movements?.value,
      files: doc.files,
    ).indexWhere((t) => t.id == current);
    final content = switch (current) {
      PanelTabs.files => AttachmentsPanel(
        key: const Key('document-attachments'),
        owner: doc.key?.id,
        ensureOwner: onSave,
        focusNode: focusNode,
      ),
      PanelTabs.related => _saved(
        (key) => RelatedView(
          panelKey: key,
          focusNode: focusNode,
          basedOnEntries: basedOnEntries,
        ),
      ),
      PanelTabs.versions => _saved(
        (key) => VersionsView(panelKey: key, doc: doc, onRestored: onRestored),
      ),
      _ => _movementsContent(context, ref, movements, current),
    };
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (node, event) {
        if (event is KeyDownEvent &&
            event.logicalKey == LogicalKeyboardKey.escape &&
            onEscape != null) {
          onEscape!();
          return KeyEventResult.handled;
        }
        return KeyEventResult.ignored;
      },
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (doc.dirty &&
              doc.posted &&
              current != PanelTabs.versions &&
              current != PanelTabs.files)
            const _StaleMovementsNote(),
          Expanded(
            child: AppTabSwitch(
              index: place < 0 ? null : place,
              child: content,
            ),
          ),
        ],
      ),
    );
  }

  Widget _saved(Widget Function(PanelKey key) view) {
    final key = doc.key;
    if (key == null) {
      // The key is shown for mouse input, not for touch.
      return Builder(
        builder: (context) => PanelMessage(
          key: const Key('panel-not-saved'),
          text: withHostKey(
            context,
            'Документ ще не записано',
            AppCommands.save,
          ),
        ),
      );
    }
    return view(key);
  }

  Widget _movementsContent(
    BuildContext context,
    WidgetRef ref,
    AsyncValue<DocMovements>? movements,
    String current,
  ) {
    if (!doc.postable) {
      return const PanelMessage(
        key: Key('panel-not-postable'),
        text:
            'Документ цього виду не проводиться: проводок і рухів регістрів '
            'немає',
      );
    }
    if (doc.isNew) {
      // The key is shown for mouse input, not for touch.
      return PanelMessage(
        key: const Key('panel-new'),
        text: AppCommands.withKey(
          context,
          "Проводки з'являться після проведення",
          postKey,
        ),
      );
    }
    if (movements == null) {
      return PanelMessage(
        key: const Key('panel-not-posted'),
        text: 'Документ не проведено.',
        action: onPost == null
            ? null
            : TextButton(
                key: const Key('panel-post'),
                onPressed: onPost,
                child: KeyLabel(
                  AppCommands.withKey(context, 'Провести', postKey),
                ),
              ),
      );
    }
    return AsyncView<DocMovements>(
      value: movements,
      compact: true,
      onRetry: () => ref.invalidate(docMovementsProvider(doc.movementsKey!)),
      data: (m) {
        if (m.isEmpty) {
          return const PanelMessage(
            key: Key('panel-no-movements'),
            text: 'Документ не формує проводок і рухів регістрів',
          );
        }
        if (current == PanelTabs.gl) {
          if (m.gl.isEmpty) {
            return const PanelMessage(
              key: Key('panel-no-gl'),
              text:
                  'Документ не формує бухгалтерських проводок — дивіться '
                  'рухи регістрів на вкладках праворуч',
            );
          }
          return GlEntriesTable(
            entries: m.gl,
            total: m.glTotal,
            doc: doc,
            focusNode: focusNode,
          );
        }
        final reg = m.registers.where((r) => r.register == current).firstOrNull;
        if (reg == null) return const SizedBox.shrink();
        return RegisterMovementsTable(movements: reg, focusNode: focusNode);
      },
    );
  }
}

/// One line of text (and an optional button) in a panel that may be only ~60 px
/// high: a dense, neutral [NoticeBanner].
class PanelMessage extends StatelessWidget {
  const PanelMessage({super.key, required this.text, this.action});

  final String text;
  final Widget? action;

  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.topCenter,
    // In a narrow window (a form beside a module's panel, 760 px) a draft's
    // panel is low: a two-line message scrolls instead of overflowing («…
    // (Ctrl+Shift+Enter)» is longer).
    child: SingleChildScrollView(
      padding: const EdgeInsets.all(DsSpace.md),
      child: NoticeBanner(
        tone: StatusTone.neutral,
        dense: true,
        text: text,
        actions: [?action],
      ),
    ),
  );
}

/// The form has unsaved changes of a posted document: the panel shows the
/// movements of the saved version.
class _StaleMovementsNote extends StatelessWidget {
  const _StaleMovementsNote();

  @override
  Widget build(BuildContext context) => const NoticeBanner(
    key: Key('panel-stale'),
    tone: StatusTone.info,
    dense: true,
    strip: true,
    text:
        'Показано рухи збереженої версії; після перепроведення вони зміняться',
  );
}

/// «Дт/Кт»: the GL entries of a document, with account names in the tooltips,
/// the subconto followed by the side's analytics R (its cost object and
/// dimensions, «… · об'єкт витрат «Альфа» · Напрям = Мобільні») and the «Разом»
/// line. The quantity and currency columns appear only if some entry has them.
/// A double click on «Дт» / «Кт» opens the account card of that account with
/// its subconto for the month of the document; Enter or a double click
/// elsewhere offers the account card, the account analysis and the trial
/// balance of either account.
///
/// An entry whose amount is a calculated number of the document
/// (`GlMovement.explains`) has «?» in the narrow first column, which on the
/// current row is a button (`action:explain-entry`). Shift+F1 and the entry
/// «Пояснення розрахунку» of the Enter menu do the same: they open the card of
/// that number.
///
/// «Рахунок витрат» is, for an entry on class 8 (the scheme «класи 8 і 9»), the
/// expense account by function to which the closing writes it off (23, 91–94;
/// `GlMovement.origin`). The column is shown only if some entry has one.
///
/// «Джерело» is the entry's `sourceLabel` from the server: the document itself
/// («Документ»), or the calculator or part of the posting that made the entry,
/// as its owner names it (the same as in the report «Регістри накопичення»).
class GlEntriesTable extends StatefulWidget {
  const GlEntriesTable({
    super.key,
    required this.entries,
    required this.doc,
    this.total,
    this.focusNode,
  });

  final List<GlMovement> entries;

  /// The server's total of [entries] (`glTotal`); if it is `null` (the server
  /// gave none), the footer is not shown.
  final GlTotal? total;
  final PanelDoc doc;
  final FocusNode? focusNode;

  @override
  State<GlEntriesTable> createState() => _GlEntriesTableState();
}

class _GlEntriesTableState extends State<GlEntriesTable> {
  /// The index of the current entry in [GlEntriesTable.entries].
  int _selected = 0;

  List<GlMovement> get entries => widget.entries;
  PanelDoc get doc => widget.doc;

  /// The build's explanation opener ([explanationOpener]); if it is `null`, the
  /// build shows no explanations and the table has no «?».
  ExplanationOpener? _opener(BuildContext context) => explanationOpenerOf(
    ProviderScope.containerOf(
      context,
      listen: false,
    ).read(activeModulesProvider),
  );

  /// Opens the card of the number that gives the amount of [g].
  void _explain(BuildContext context, GlMovement g) {
    final (id, subject) = (doc.id, g.explains);
    final opener = _opener(context);
    if (id == null || subject == null || opener == null) return;
    opener.open(context, (
      doc: id,
      subject: subject,
      version: doc.version,
    )).ignore();
  }

  int _no(GlMovement g) => entries.indexOf(g) + 1;

  /// The object whose currency an entry's amount is in: the entry itself.
  static const _entry = 'entry';

  static bool _has(String? v) {
    if (v == null || v.isEmpty) return false;
    return !(Decimal.tryParse(v)?.isZero ?? false);
  }

  @override
  Widget build(BuildContext context) {
    final showQty = entries.any((g) => _has(g.qty));
    final showCur = entries.any((g) => _has(g.curAmount));
    final total = widget.total;
    // «Валюта → Сума у валюті → Сума, грн»: an entry has its own currency
    // (`currency`), shown as the derived column of [_entry].
    final currencyKey = ColumnPolicy.currencyKeyOf(_entry);
    final amounts = ColumnPolicy.order([
      const PolicyColumn('amount', isAmount: true),
      if (showQty) const PolicyColumn('qty'),
      if (showCur)
        const PolicyColumn('curAmount', currencyOf: _entry, isAmount: true),
    ]);
    final amountColumns = <String, GridColumn<GlMovement>>{
      currencyKey: GridColumn(
        id: 'currency',
        role: ColumnRole.code,
        label: 'Валюта',
        value: (g) => g.curAmount == null ? '' : g.currency ?? '',
      ),
      'curAmount': GridColumn(
        id: 'curAmount',
        role: ColumnRole.amount,
        label: 'Сума у валюті',
        value: (g) => ColumnPolicy.showsCurrencyAmount(g.currency)
            ? Fmt.amount(g.curAmount)
            : '',
      ),
      'amount': GridColumn(
        id: 'amount',
        role: ColumnRole.amount,
        label: showCur ? 'Сума, грн' : 'Сума',
        value: (g) => Fmt.amount(g.amount),
        // On a phone the amount of the entry is on the right of its card,
        // whatever numbers follow it (not «Кількість», the last number, which
        // is empty in most entries).
        card: RowCardPlace.amount,
      ),
      'qty': GridColumn(
        id: 'qty',
        role: ColumnRole.amount,
        label: 'Кількість',
        value: (g) => Fmt.qty(g.qty),
      ),
    };
    final explains = entries.any((g) => g.explains != null);
    final opener = _opener(context);
    final origins = entries.any((g) => g.origin != null);
    return DenseTable<GlMovement>(
      key: const Key('panel-gl-table'),
      // The cells are addressed (`grid:postings/<p>/<column>`): a script and
      // the run of the screens read one value.
      semanticsId: 'postings',
      focusNode: widget.focusNode,
      rows: entries,
      onActivate: (_, g) => _drillMenu(context, g),
      onSelectionChanged: (i, _) {
        if (i != _selected) setState(() => _selected = i);
      },
      onKey: (event, selected) {
        if (!AppCommands.isExplain(event)) return KeyEventResult.ignored;
        if (selected < 0 || selected >= entries.length) {
          return KeyEventResult.ignored;
        }
        final g = entries[selected];
        if (g.explains == null || opener == null) {
          return KeyEventResult.ignored;
        }
        _explain(context, g);
        return KeyEventResult.handled;
      },
      footer: total == null
          ? null
          : GridFooter(
              key: const Key('panel-gl-total'),
              children: [
                Text(
                  [
                    'Разом: ${Fmt.amount(total.amount)}',
                    if (total.qty case final qty?) 'кількість ${Fmt.qty(qty)}',
                    if (total.curAmount case final cur?)
                      'вал. сума ${Fmt.amountIn(cur, total.currency)}',
                  ].join(' · '),
                ),
              ],
            ),
      columns: [
        // «?» of an entry with an explanation: a button on the current row
        // (one on the screen), a mark on the others.
        if (explains && opener != null)
          GridColumn(
            id: 'explains',
            role: ColumnRole.mark,
            label: '',
            title: opener.label,
            value: (g) => g.explains == null ? '' : '?',
            sortable: false,
            builder: (context, g) => switch (g.explains) {
              null => const SizedBox.shrink(),
              _ when entries.indexOf(g) == _selected => Center(
                child: ExplainButton.cell(
                  key: const Key('gl-explain'),
                  id: 'explain-entry',
                  onPressed: () => _explain(context, g),
                ),
              ),
              _ => Center(
                child: Icon(
                  DsIcons.question,
                  size: DsSize.iconSm,
                  color: Theme.of(context).colorScheme.onSurfaceVariant,
                ),
              ),
            },
          ),
        // Each calculator numbers its own lines (1, 2, 1…), so the panel
        // numbers the document's entries consecutively, in the server's order.
        GridColumn(
          id: 'lineNo',
          role: ColumnRole.code,
          label: '№',
          value: (g) => '${_no(g)}',
          sortValue: _no,
        ),
        GridColumn(
          id: 'dr',
          role: ColumnRole.code,
          label: 'Дт',
          value: (g) => g.dr,
          builder: (context, g) => _AccountCell(
            account: g.dr,
            name: g.drName,
            debit: true,
            onOpen: () =>
                openAccountCard(context, doc, g.dr, g.drSubIds, g.drSub),
          ),
        ),
        GridColumn(
          id: 'drSub',
          label: 'Аналітика Дт',
          value: (g) => _sideText(g.drSub, g.drAnalytics, ' / ', ' · '),
          tooltip: (g) => _sideText(g.drSub, g.drAnalytics, '\n', '\n'),
          flex: 3,
        ),
        if (origins)
          GridColumn(
            id: 'origin',
            role: ColumnRole.code,
            label: 'Рахунок витрат',
            title:
                'Рахунок витрат за функцією, на який закриття місяця спише '
                'витрату класу 8',
            // The account and the analytics R it keeps for the closing.
            value: (g) => [
              g.origin ?? '',
              for (final v in g.originAnalytics) v.text,
            ].where((t) => t.isNotEmpty).join(' · '),
            tooltip: (g) => [
              g.originName,
              for (final v in g.originAnalytics) v.text,
            ].where((t) => t.isNotEmpty).join('\n'),
          ),
        GridColumn(
          id: 'cr',
          role: ColumnRole.code,
          label: 'Кт',
          value: (g) => g.cr,
          builder: (context, g) => _AccountCell(
            account: g.cr,
            name: g.crName,
            debit: false,
            onOpen: () =>
                openAccountCard(context, doc, g.cr, g.crSubIds, g.crSub),
          ),
        ),
        GridColumn(
          id: 'crSub',
          label: 'Аналітика Кт',
          value: (g) => _sideText(g.crSub, g.crAnalytics, ' / ', ' · '),
          tooltip: (g) => _sideText(g.crSub, g.crAnalytics, '\n', '\n'),
          flex: 3,
        ),
        for (final key in amounts) ?amountColumns[key],
        GridColumn(
          id: 'content',
          label: 'Зміст',
          value: (g) => g.content,
          flex: 3,
        ),
        GridColumn(
          id: 'sourceLabel',
          role: ColumnRole.code,
          label: 'Джерело',
          value: (g) => g.sourceLabel,
        ),
      ],
    );
  }

  Future<void> _drillMenu(BuildContext context, GlMovement g) async {
    final org = doc.org;
    final (from, to) = monthOf(doc.date);
    final options = <(String, VoidCallback)>[
      if ((g.explains, _opener(context)) case (_?, final opener?))
        (
          AppCommands.withKey(context, opener.label, AppCommands.explain),
          () => _explain(context, g),
        ),
      for (final (acc, subs, names) in [
        (g.dr, g.drSubIds, g.drSub),
        (g.cr, g.crSubIds, g.crSub),
      ])
        if (acc.isNotEmpty) ...[
          (
            'Картка рахунку $acc'
                '${names.every((n) => n.isEmpty) ? '' : ' (${_joinNames(names, ' / ')})'}',
            () => openAccountCard(context, doc, acc, subs, names),
          ),
          (
            'Аналіз рахунку $acc',
            () => context.push(
              AppRoutes.report(
                'account_analysis',
                params: {'org': org, 'from': from, 'to': to, 'account': acc},
                run: true,
              ),
            ),
          ),
          (
            'ОСВ за рахунком $acc',
            () => context.push(
              AppRoutes.report(
                'trial_balance',
                params: {
                  'org': org,
                  'from': from,
                  'to': to,
                  'account': acc,
                  ..._firstDetail(context, acc),
                },
                run: true,
              ),
            ),
          ),
        ],
    ];
    final chosen = await showAppDialog<int>(
      context,
      builder: (context) => DrillMenuDialog<int>(
        key: const Key('gl-drill-menu'),
        title: 'Проводка № ${_no(g)}: Дт ${g.dr} Кт ${g.cr}',
        options: [
          for (var i = 0; i < options.length; i++)
            DrillMenuOption(
              key: Key('gl-drill-$i'),
              value: i,
              label: options[i].$1,
            ),
        ],
      ),
    );
    if (chosen != null && context.mounted) options[chosen].$2();
  }
}

String _joinNames(List<String> names, String sep) =>
    names.where((n) => n.isNotEmpty).join(sep);

/// The analytics of a side: its subconto joined by [sep], then its analytics
/// R (the cost object, the dimensions) joined by [rSep]:
/// «Розробка / Альфа-Трейд · об'єкт витрат «Альфа» · Напрям = Мобільні».
String _sideText(
  List<String> sub,
  List<SideAnalytic> r,
  String sep,
  String rSep,
) => [
  _joinNames(sub, sep),
  for (final v in r) v.text,
].where((t) => t.isNotEmpty).join(rSep);

/// First and last day (`YYYY-MM-DD`) of the month of [date].
(String, String) monthOf(String date) {
  final p = Period.tryParse(date.length >= 7 ? date.substring(0, 7) : date);
  if (p == null) return (date, date);
  return (p.fromIso, p.toIso);
}

/// The detail of «ОСВ по рахунку» from a posting: «Деталізація 1» is the first
/// subconto kind of [account]; while the chart is not loaded, it is the first
/// subconto of the account by the old `bySubconto`.
Map<String, Object> _firstDetail(BuildContext context, String account) {
  final accounts = ProviderScope.containerOf(
    context,
    listen: false,
  ).read(accountsProvider).value;
  final kinds = accounts?[account]?.subconto ?? const <String>[];
  return kinds.isEmpty ? {'bySubconto': 1} : {'detail1': kinds.first};
}

/// Opens «Картка рахунку [account]» for the month of [doc] with the subconto of
/// the entry ([subIds], blank positions skipped). [subNames] (`drSub$`, the
/// same positions) go along as `subN$`, so the report shows names, not ids.
void openAccountCard(
  BuildContext context,
  PanelDoc doc,
  String account,
  List<String?> subIds, [
  List<String> subNames = const [],
]) {
  if (account.isEmpty) return;
  final (from, to) = monthOf(doc.date);
  unawaitedPush(
    context,
    AppRoutes.report(
      'account_card',
      params: {
        'org': doc.org,
        'from': from,
        'to': to,
        'account': account,
        for (var i = 0; i < subIds.length && i < 3; i++)
          if (subIds[i] != null) ...{
            'sub${i + 1}': subIds[i],
            if (i < subNames.length && subNames[i].isNotEmpty)
              'sub${i + 1}\$': subNames[i],
          },
      },
      run: true,
    ),
  );
}

/// `context.push` whose result nobody waits for.
void unawaitedPush(BuildContext context, String location) {
  context.push<Object?>(location).ignore();
}

class _AccountCell extends StatelessWidget {
  const _AccountCell({
    required this.account,
    required this.name,
    required this.debit,
    required this.onOpen,
  });

  final String account;
  final String name;

  /// The debit side (Дт), else the credit side (Кт): «virno» colours
  /// the two sides differently.
  final bool debit;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final grid = GridStyle.of(context);
    final text = Text(
      account,
      maxLines: 1,
      overflow: TextOverflow.clip,
      style: const TextStyle(decoration: TextDecoration.underline)
          .merge(debit ? grid.debitText : grid.creditText),
    );
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onDoubleTap: onOpen,
      child: Align(
        alignment: Alignment.centerLeft,
        child: Tooltip(
          message: name.isEmpty
              ? AppCommands.byInput(
                  context,
                  keys: 'Картка рахунку $account (подвійне клацання)',
                  touch: 'Рахунок $account',
                )
              : AppCommands.byInput(
                  context,
                  keys: '$account $name\nПодвійне клацання — картка рахунку',
                  touch: '$account $name',
                ),
          child: text,
        ),
      ),
    );
  }
}

/// A rate in basis points as a percent: `2000` → «20 %», `700` → «7 %», `1250`
/// → «12,5 %» («Ставка, б.п. 2000»).
String basisPointsText(Object? value) {
  final bp = int.tryParse('${value ?? ''}');
  if (bp == null) return value?.toString() ?? '';
  final whole = bp ~/ 100;
  final rest = (bp % 100).abs();
  if (rest == 0) return '$whole %';
  final frac = rest % 10 == 0
      ? '${rest ~/ 10}'
      : rest.toString().padLeft(2, '0');
  return '$whole,$frac %';
}

/// The movements of one accumulation register: date, kind of movement,
/// dimensions (with representations) and resources. A double click (or Enter)
/// on a row opens the card of its dimension objects.
class RegisterMovementsTable extends StatelessWidget {
  const RegisterMovementsTable({
    super.key,
    required this.movements,
    this.focusNode,
  });

  final RegisterMovements movements;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final reg = movements;
    if (reg.dims.isEmpty && reg.resources.isEmpty) {
      final cols = reg.columns;
      return DenseTable<Map<String, Object?>>(
        semanticsId: 'movements.${reg.register}',
        focusNode: focusNode,
        rows: reg.rows,
        columns: [
          for (final c in cols)
            GridColumn(
              id: c,
              role: _looksNumeric(reg, c) ? ColumnRole.amount : ColumnRole.text,
              label: _columnLabel(c),
              value: (row) => _cellText(c, row),
              flex: 2,
            ),
        ],
      );
    }
    final refDims = [
      for (final d in reg.dims)
        if (_isRef(d)) d,
    ];
    final dims = {for (final d in reg.dims) d.name: d};
    final resources = {for (final r in reg.resources) r.name: r};
    final amount = _cardAmountOf(reg.resources);
    // «Валюта → Сума у валюті → Сума, грн» by `currencyOf`, not
    // by the order the register declares its resources in
    final order = ColumnPolicy.order([
      for (final d in reg.dims)
        PolicyColumn(d.name, holdsCurrencyCode: !_isRef(d)),
      for (final r in reg.resources)
        PolicyColumn(
          r.name,
          currencyOf: r.currencyOf,
          isAmount: r.kind == FieldKind.amount.wire,
        ),
    ]);
    return DenseTable<Map<String, Object?>>(
      semanticsId: 'movements.${reg.register}',
      focusNode: focusNode,
      rows: reg.rows,
      onActivate: refDims.isEmpty
          ? null
          : (_, row) => _openDimension(context, refDims, row),
      columns: [
        GridColumn(
          id: 'date',
          role: ColumnRole.date,
          label: 'Дата',
          value: (row) => _cellText('date', row),
        ),
        GridColumn(
          id: 'sign',
          role: ColumnRole.code,
          label: 'Вид руху',
          value: (row) => _cellText('sign', row),
        ),
        for (final key in order)
          if (dims[key] case final d?)
            GridColumn(
              id: d.name,
              label: d.label,
              value: (row) =>
                  (row['${d.name}\$'] ?? row[d.name] ?? '').toString(),
              flex: 2,
            )
          else if (resources[key] case final res?)
            GridColumn(
              id: res.name,
              role: ColumnRole.amount,
              label: res.label,
              value: (row) => _resourceText(res, dims, row),
              card: res == amount ? RowCardPlace.amount : null,
            )
          else
            GridColumn(
              id: key,
              role: ColumnRole.code,
              label: 'Валюта',
              value: (row) => (row[key] ?? '').toString(),
            ),
      ],
    );
  }

  static bool _isRef(RegisterColumn d) =>
      d.refType != null && d.refType!.isNotEmpty;

  /// The resource that a collapsed movement card shows on the right: the first
  /// amount in hryvnias (`AMOUNT` without `currencyOf`), or else the first
  /// amount. It is not the last number of the row, such as «ПДВ», «Сума у
  /// валюті» or «Кількість». `null` if there is no amount: the card then
  /// follows the grid's rule.
  static RegisterColumn? _cardAmountOf(List<RegisterColumn> resources) {
    final amounts = [
      for (final r in resources)
        if (r.kind == FieldKind.amount.wire && !r.basisPoints) r,
    ];
    return amounts.where((r) => r.currencyOf == null).firstOrNull ??
        amounts.firstOrNull;
  }

  /// The text of a resource; a currency amount is blank in a hryvnia row
  /// ([ColumnPolicy]).
  static String _resourceText(
    RegisterColumn res,
    Map<String, RegisterColumn> dims,
    Map<String, Object?> row,
  ) {
    final cur = res.currencyOf;
    if (cur != null) {
      final dim = dims[cur];
      final code = ColumnPolicy.currencyIn(
        row,
        cur,
        holdsCurrencyCode: dim != null && !_isRef(dim),
      );
      if (!ColumnPolicy.showsCurrencyAmount(code)) return '';
    }
    // The kind of a resource is a string of the model yet
    // (`RegisterColumn.kind`).
    if (res.basisPoints) return basisPointsText(row[res.name]);
    if (res.kind == FieldKind.amount.wire) return Fmt.amount(row[res.name]);
    if (res.kind == FieldKind.qty.wire) return Fmt.qty(row[res.name]);
    return row[res.name]?.toString() ?? '';
  }

  Future<void> _openDimension(
    BuildContext context,
    List<RegisterColumn> dims,
    Map<String, Object?> row,
  ) async {
    // A dimension that can hold any catalog opens the catalog that its row
    // names (not «Сервер не містить довідника «catalog»»); a row that does not
    // name it offers nothing for that dimension.
    final targets = [
      for (final d in dims)
        if (row[d.name] case final Object id when id.toString().isNotEmpty)
          if (d.refType == FieldMeta.anyDocumentRef ||
              d.catalogTypeIn(row) != null)
            (d, id.toString(), (row['${d.name}\$'] ?? id).toString()),
    ];
    if (targets.isEmpty) return;
    var pick = 0;
    if (targets.length > 1) {
      final chosen = await showAppDialog<int>(
        context,
        builder: (context) => DrillMenuDialog<int>(
          key: const Key('reg-drill-menu'),
          title: 'Відкрити',
          options: [
            for (var i = 0; i < targets.length; i++)
              DrillMenuOption(
                key: Key('reg-drill-$i'),
                value: i,
                label: '${targets[i].$1.label}: ${targets[i].$3}',
              ),
          ],
        ),
      );
      if (chosen == null || !context.mounted) return;
      pick = chosen;
    }
    final (dim, id, _) = targets[pick];
    final location = dim.refType == FieldMeta.anyDocumentRef
        ? AppRoutes.document(id)
        : AppRoutes.catalogItem(dim.catalogTypeIn(row)!, id);
    unawaitedPush(context, location);
  }

  static String _columnLabel(String key) {
    final k = key.endsWith(r'$') ? key.substring(0, key.length - 1) : key;
    return switch (k) {
      'date' => 'Дата',
      'sign' => 'Вид руху',
      'qty' => 'Кількість',
      'amount' => 'Сума',
      'org' => 'Організація',
      'warehouse' => 'Склад',
      'item' => 'Номенклатура',
      'counterparty' => 'Контрагент',
      'contract' => 'Договір',
      'account' => 'Рахунок',
      'currency' => 'Валюта',
      'employee' => 'Працівник',
      'lineNo' => '№',
      _ => k,
    };
  }

  static String _cellText(String key, Map<String, Object?> row) {
    final v = row[key];
    if (v == null) return '';
    if (key == 'sign') {
      return v.toString() == '1' || v.toString() == '+1'
          ? 'Надходження'
          : (v.toString() == '-1' ? 'Вибуття' : v.toString());
    }
    if (key == 'date') return Fmt.date(v.toString());
    if (v is String && RegExp(r'^-?\d+\.\d+$').hasMatch(v)) {
      return Fmt.decimal(v);
    }
    return v.toString();
  }

  static bool _looksNumeric(RegisterMovements reg, String key) {
    if (key == 'sign' || key == 'date') return false;
    for (final r in reg.rows) {
      final v = r[key];
      if (v == null) continue;
      if (v is num) return true;
      return v is String && RegExp(r'^-?\d+(\.\d+)?$').hasMatch(v);
    }
    return false;
  }
}

/// The kinds of «Створити на підставі…» on the empty «Пов'язані документи» tab:
/// the form's «Ввести на підставі» entries (`doc.basedOnOption.list`, the same
/// list as in «⋮» and «На підставі ▾»), watched through the [ref] of the place
/// that shows them. An empty list means that the document has no kinds.
typedef BasedOnEntries = List<ActionMenuEntry> Function(WidgetRef ref);

/// «Пов'язані документи» is the subordination structure (BAS: «Структура
/// подчиненности»): the «на підставі» chain from its root down, as a tree-table
/// ([TreeTable]). A row shows what the journal shows about the document: the
/// kind, number and date (the form's document in bold), whom it concerns, the
/// total and the state; a document marked for deletion is struck through, with
/// its mark.
///
/// The keys are those of a tree («Пов'язані документи»): ↑ ↓ PgUp PgDn Home
/// End; → ← open and close a row or go to a child and to the parent; Enter and
/// a double click open the document. «Назад» from it returns to the same tab
/// and the same row ([PageStorage] keeps the row). If the document is alone in
/// the tree, the tab shows «Пов'язаних документів немає» and «Створити на
/// підставі…» with the kinds of [basedOnEntries] (with no kinds, only the
/// text).
class RelatedView extends ConsumerStatefulWidget {
  const RelatedView({
    super.key,
    required this.panelKey,
    this.focusNode,
    this.basedOnEntries,
  });

  final PanelKey panelKey;

  /// The focus of the panel (Ctrl+Shift+D, «⋮ → Структура
  /// підпорядкованості» put the keyboard there): the tree, or the button
  /// «Створити на підставі…» of an empty one.
  final FocusNode? focusNode;
  final BasedOnEntries? basedOnEntries;

  /// The text of the empty tab.
  static const emptyText = "Пов'язаних документів немає";

  /// The button of the empty tab.
  static const basedOnLabel = 'Створити на підставі…';

  /// «Стан» of a repeat: the document is shown above.
  static const shownAbove = '↑ показано вище';

  /// «Зв'язок» of a document of the group «За розрахунками»
  /// and its tooltip.
  static const bySettlement = 'за розрахунками';
  static const bySettlementHint =
      'Без посилання: закрив борг за цим документом за порядком погашення '
      'в межах договору, як в «Аналізі розрахунків». Після перепроведення '
      'документів заднім числом може змінитися.';

  @override
  ConsumerState<RelatedView> createState() => _RelatedViewState();
}

class _RelatedViewState extends ConsumerState<RelatedView> {
  /// The focus node of «Створити на підставі…» on the empty tab. It is a
  /// separate node, because the node of the panel keeps the key handler of the
  /// table it had before (a `Focus` without its own handler does not replace
  /// it).
  final _basedOnFocus = FocusNode(debugLabel: 'related-based-on');
  FocusScopeNode? _scope;

  /// What is shown now: the tree, or the empty tab.
  bool _empty = false;

  /// The id under which the form page stores the row the cursor was on: a
  /// rebuilt tree (after the document is saved, or on return from an opened
  /// one) puts the cursor there again.
  String get _cursorId => 'related-cursor-${widget.panelKey.id}';

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final scope = FocusScope.of(context);
    if (!identical(scope, _scope)) {
      _scope?.removeListener(_onScopeFocus);
      _scope = scope..addListener(_onScopeFocus);
    }
  }

  @override
  void dispose() {
    _scope?.removeListener(_onScopeFocus);
    _basedOnFocus.dispose();
    super.dispose();
  }

  /// If the panel itself took the keyboard (Ctrl+Shift+D or «⋮ → Структура
  /// підпорядкованості» put it on the panel's scope, and the tab has no panel
  /// node), passes it to the tree or to «Створити на підставі…».
  void _onScopeFocus() {
    if (!mounted || !(_scope?.hasPrimaryFocus ?? false)) return;
    final node = _empty ? _basedOnFocus : widget.focusNode;
    if (node?.context != null) node!.requestFocus();
  }

  /// The tree: Enter on a repeat goes to where the document is first shown, and
  /// on a group opens or closes it.
  final _tree = GlobalKey<TreeTableState<RelatedRow>>();

  /// The pages that «ще N…» asked for, keyed by [RelatedRows.loadedKey]: the
  /// document, the group and the page offsets in order
  /// ([docRelatedPageProvider]).
  final _asked =
      <String, ({String node, RelatedGroup group, List<int> offsets})>{};

  /// The page whose first document takes the cursor when the page arrives, and
  /// the row its documents go under.
  ({RelatedPageKey page, String under})? _cursorTo;

  @override
  void didUpdateWidget(RelatedView oldWidget) {
    super.didUpdateWidget(oldWidget);
    // Another revision of the document: its tree starts cut again.
    if (oldWidget.panelKey != widget.panelKey) _asked.clear();
  }

  RelatedPageKey _pageKey(String node, RelatedGroup group, int offset) =>
      (panel: widget.panelKey, node: node, group: group, offset: offset);

  @override
  Widget build(BuildContext context) {
    final panelKey = widget.panelKey;
    final value = ref.watch(docRelatedProvider(panelKey));
    final types = ref.watch(documentTypesProvider).value ?? const [];
    final recorded = ref.watch(recordedTypesProvider);
    bool postable(RelatedNode n) => !recorded.contains(n.type);
    String typeLabel(RelatedNode n) {
      if (n.typeLabel case final label? when label.isNotEmpty) return label;
      for (final t in types) {
        if (t.code == n.type) return t.label;
      }
      return n.type;
    }

    return AsyncView<RelatedForest>(
      value: value,
      compact: true,
      onRetry: () => ref.invalidate(docRelatedProvider(panelKey)),
      data: (forest) {
        _takeScopeKeyboard(empty: forest.isAlone);
        if (forest.isAlone) return _emptyTab();
        // The pages «ще N…» brought, up to one on its way or failed.
        final loaded = <String, RelatedLoaded>{};
        final waiting = <String>{};
        final failed = <String>{};
        for (final MapEntry(key: k, value: asked) in _asked.entries) {
          final children = <RelatedNode>[];
          int? left;
          pages:
          for (final offset in asked.offsets) {
            switch (ref.watch(
              docRelatedPageProvider(_pageKey(asked.node, asked.group, offset)),
            )) {
              case AsyncData(:final value):
                children.addAll(value.children);
                left = value.more;
              case AsyncError():
                failed.add(k);
                break pages;
              default:
                waiting.add(k);
                break pages;
            }
          }
          if (left != null) loaded[k] = (children: children, more: left);
        }
        _moveCursorToPage();
        final layout = RelatedRows.of(forest, loaded: loaded);
        String moreText(RelatedMoreRow m) {
          final k = RelatedRows.loadedKey(m.doc.id, m.group);
          if (waiting.contains(k)) return 'Завантаження…';
          if (failed.contains(k)) {
            return '${m.label} Не вдалося дочитати'
                '${AppCommands.byInput(context, keys: ': Enter — ще раз', touch: '')}';
          }
          return m.label;
        }

        final docs = [
          for (final r in layout.all)
            if (r is RelatedDocRow) r.doc,
        ];
        final party = partyColumnLabelOf([
          for (final n in docs) (n.counterparty, n.employees),
        ]);
        final links = docs.any((n) => n.link != null || n.settlement != null);
        // «Зв'язок» and «Сума» are never cut («оплачено 900,00 з
        // 1 200,00» at 1280×700): measured columns, as wide as their longest
        // text (ColumnRole)
        final storage = PageStorage.maybeOf(context);
        final current = layout.firstShow[panelKey.id];
        final tree = TreeTable<RelatedRow>(
          key: _tree,
          semanticsId: 'related',
          roots: layout.roots,
          childrenOf: (r) => r.children,
          keyOf: (r) => r.key,
          focusNode: widget.focusNode,
          initialCursor:
              storage?.readState(context, identifier: _cursorId) ?? current,
          onCursorChanged: (r) =>
              storage?.writeState(context, r.key, identifier: _cursorId),
          onActivate: (r) => _activate(r, layout, failed),
          findText: (r) => r is RelatedDocRow ? r.doc.number : '',
          rowTextStyle: (context, r) => _rowStyle(context, r),
          columns: [
            GridColumn(
              label: 'Документ',
              value: (r) => switch (r) {
                RelatedDocRow(:final doc) =>
                  '${typeLabel(doc)} ${doc.number} від ${Fmt.date(doc.date)}',
                final RelatedGroupRow g => g.label,
                final RelatedMoreRow m => moreText(m),
              },
              flex: 4,
              id: 'document',
              card: RowCardPlace.title,
            ),
            if (links)
              GridColumn(
                role: ColumnRole.code,
                label: 'Зв\'язок',
                value: _linkText,
                tooltip: _linkHint,
                id: 'link',
              ),
            if (party != null)
              GridColumn(
                label: party,
                value: (r) =>
                    r is RelatedDocRow ? r.doc.counterparty ?? '' : '',
                flex: 3,
                id: 'party',
              ),
            GridColumn(
              role: ColumnRole.amount,
              label: 'Сума',
              value: _amountText,
              tooltip: _amountHint,
              id: 'total',
              card: RowCardPlace.amount,
            ),
            GridColumn(
              role: ColumnRole.status,
              label: 'Стан',
              value: (r) => switch (r) {
                RelatedDocRow(:final doc) when doc.isRepeat =>
                  RelatedView.shownAbove,
                RelatedDocRow(:final doc) when doc.damaged.isNotEmpty =>
                  damagedLabel,
                RelatedDocRow(:final doc) => docStatusLook(
                  doc.status,
                  deletionMark: doc.deletionMark,
                  postable: postable(doc),
                ).label,
                RelatedGroupRow() || RelatedMoreRow() => '',
              },
              id: 'status',
              card: RowCardPlace.state,
              builder: (context, r) => switch (r) {
                // A damaged document says so, as in the journal.
                RelatedDocRow(:final doc)
                    when !doc.isRepeat && doc.damaged.isNotEmpty =>
                  Align(
                    alignment: AlignmentDirectional.centerStart,
                    child: StatusPill(
                      key: const Key('related-damaged'),
                      tone: StatusTone.error,
                      label: damagedLabel,
                      tooltip: damagedHint(doc.damaged),
                    ),
                  ),
                RelatedDocRow(:final doc) when !doc.isRepeat => Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: DocStatusBadge(
                    status: doc.status,
                    deletionMark: doc.deletionMark,
                    postable: postable(doc),
                    withTooltip: false,
                  ),
                ),
                _ => OverflowText(
                  r is RelatedDocRow ? RelatedView.shownAbove : '',
                  style: GridStyle.of(context)
                      .cellText()
                      .merge(_rowStyle(context, r)),
                ),
              },
            ),
          ],
        );
        // Ins runs «Створити на підставі…» for the document of the row under
        // the cursor («Пов'язані документи»).
        return KeyedSubtree(
          key: const Key('related-tree'),
          child: ActionHost(
            actions: [
              AppAction(
                id: 'relatedBasedOn',
                label: RelatedView.basedOnLabel,
                shortcut: AppCommands.create,
                run: () async {
                  final row = _tree.currentState?.current?.node;
                  if (row != null) await _basedOnMenu(row.doc);
                  return null;
                },
              ),
            ],
            child: tree,
          ),
        );
      },
    );
  }

  /// The style of a row: the form's document is bold, a document marked for
  /// deletion is struck through, a repeat is muted, a group is bold and «ще N…»
  /// is muted.
  TextStyle? _rowStyle(BuildContext context, RelatedRow r) {
    final grid = GridStyle.of(context);
    return switch (r) {
      RelatedGroupRow() => grid.cellText(emphasis: true),
      RelatedMoreRow() => grid.lookText(GridCellLook.muted),
      RelatedDocRow(:final doc) => () {
        final marked = doc.deletionMark ? grid.deletedRowText : null;
        if (doc.isRepeat) {
          return grid.lookText(GridCellLook.muted).merge(marked);
        }
        if (doc.id != widget.panelKey.id) return marked;
        return (marked ?? const TextStyle()).copyWith(
          fontWeight: DsFontWeight.strong,
        );
      }(),
    };
  }

  /// «Зв'язок»: how the document refers to the one above it.
  static String _linkText(RelatedRow r) => switch (r) {
    RelatedDocRow(:final doc) when doc.settlement != null =>
      RelatedView.bySettlement,
    RelatedDocRow(doc: RelatedNode(:final link?)) => link.kind.label,
    _ => '',
  };

  /// The tooltip of «Зв'язок»: the field that holds the link and the other link
  /// kinds of the pair; for «за розрахунками», that the link is calculated.
  static String _linkHint(RelatedRow r) {
    if (r is! RelatedDocRow) return '';
    final doc = r.doc;
    if (doc.settlement != null) return RelatedView.bySettlementHint;
    final link = doc.link;
    if (link == null) return '';
    return [
      if (link.fieldLabel case final f? when f.isNotEmpty) 'Поле «$f»',
      if (link.also.isNotEmpty)
        'Також: ${link.also.map((k) => k.label).join(', ')}',
    ].join('\n');
  }

  /// «Сума»: the total as in the journal; for an invoice, how much of it is
  /// paid; for «за розрахунками», how much of the debt it closed. The server
  /// gives the numbers.
  static String _amountText(RelatedRow r) {
    if (r is! RelatedDocRow) return '';
    final doc = r.doc;
    final cur = doc.currency;
    if (doc.settlement case final closed?) {
      return 'закрито ${Fmt.amountIn(closed, cur)}';
    }
    if (doc.payment case final p?) {
      return 'оплачено ${Fmt.amountIn(p.paid, cur)} '
          'з ${Fmt.amountIn(p.total, cur)}';
    }
    return Fmt.amountIn(doc.total, cur);
  }

  static String _amountHint(RelatedRow r) {
    if (r is! RelatedDocRow) return '';
    final doc = r.doc;
    if (doc.settlement != null && doc.total != null) {
      return 'Сума документа: ${Fmt.amountIn(doc.total, doc.currency)}';
    }
    return '';
  }

  /// Enter, F2 or a double click: a document opens (except the form's own), a
  /// repeat moves the cursor to where the document is first shown, a group
  /// opens or closes, and «ще N…» asks for the next documents (a failed page is
  /// requested again).
  void _activate(RelatedRow r, RelatedRows layout, Set<String> failed) {
    final tree = _tree.currentState;
    switch (r) {
      case RelatedDocRow(:final doc) when doc.isRepeat:
        if (layout.firstShow[doc.id] case final first?) tree?.reveal(first);
      case RelatedDocRow(:final doc):
        if (doc.id == widget.panelKey.id) return;
        // On return, the tree is read again: the opened document may have been
        // marked for deletion, posted or unposted, and its row shows that at
        // once (the key of the tree is this form's revision).
        unawaited(
          pushPage<void>(context, AppRoutes.document(doc.id)).then((_) {
            if (mounted) ref.invalidate(docRelatedProvider(widget.panelKey));
          }),
        );
      case RelatedGroupRow():
        final at = tree?.rows.indexWhere((x) => x.key == r.key) ?? -1;
        if (at >= 0) tree!.toggle(at);
      case final RelatedMoreRow more:
        _askMore(more, again: failed);
    }
  }

  /// «ще N…»: requests the page of documents after those shown; the cursor goes
  /// to the first of them when it arrives ([_moveCursorToPage]).
  void _askMore(RelatedMoreRow more, {required Set<String> again}) {
    final k = RelatedRows.loadedKey(more.doc.id, more.group);
    final asked = _asked[k];
    if (again.contains(k) && asked != null) {
      ref.invalidate(
        docRelatedPageProvider(
          _pageKey(more.doc.id, more.group, asked.offsets.last),
        ),
      );
      return;
    }
    if (asked?.offsets.contains(more.offset) ?? false) return;
    // The documents of the page go under the same parent row as «ще N…»
    // ([RelatedRows]: `<row of the group>/#<group>…`).
    final under = more.key.substring(0, more.key.lastIndexOf('/#'));
    setState(() {
      _asked[k] = (
        node: more.doc.id,
        group: more.group,
        offsets: [...?asked?.offsets, more.offset],
      );
      _cursorTo = (
        page: _pageKey(more.doc.id, more.group, more.offset),
        under: under,
      );
    });
  }

  /// The page that Enter on «ще N…» asked for has arrived: the cursor goes to
  /// its first document, where «ще N…» was.
  void _moveCursorToPage() {
    final to = _cursorTo;
    if (to == null) return;
    final page = ref.watch(docRelatedPageProvider(to.page));
    if (page is! AsyncData<RelatedPage>) return;
    _cursorTo = null;
    final first = page.value.children.firstOrNull;
    if (first == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _tree.currentState?.reveal('${to.under}/${first.id}');
    });
  }

  /// «Створити на підставі…» of [doc] (Ins on its row; on a group or «ще N…»,
  /// of the document they are under): the kinds of «⋮» for the form's document,
  /// or the server's kinds (`doc.basedOnOption.list`) for another one; picking
  /// one opens its new document.
  Future<void> _basedOnMenu(RelatedNode doc) async {
    final place = _tree.currentState?.menuPlace() ?? Offset.zero;
    final List<ActionMenuEntry> entries;
    if (doc.id == widget.panelKey.id) {
      entries = widget.basedOnEntries?.call(ref) ?? const [];
    } else {
      final List<BasedOnOption> options;
      try {
        options = await ref.read(apiProvider).docBasedOnOptions(doc.id);
      } on Object catch (e) {
        if (mounted) showErrorSnack(context, e);
        return;
      }
      if (!mounted) return;
      final posted = doc.status == DocStatus.posted;
      entries = [
        for (final o in options)
          ActionMenuEntry(
            id: 'based-on-${o.type}',
            label: o.label,
            hint: o.reason,
            disabledReason: !o.available
                ? o.reason ?? 'Недоступно для цього документа'
                : o.needsPost && !posted
                ? 'Спершу проведіть ${doc.number}'
                : null,
            onPressed: o.available && (posted || !o.needsPost)
                ? () => unawaited(_enterBasedOn(doc, o))
                : null,
          ),
      ];
    }
    if (!mounted) return;
    if (entries.isEmpty) {
      showSnack(context, 'На підставі ${doc.number} нічого не створюється');
      return;
    }
    await showEntryMenu(context, position: place, entries: entries);
  }

  /// The new document of [option] on [doc] opens (`doc.new` with
  /// `basedOn`, as from a target of the assistant); back from it the tree
  /// is read again.
  Future<void> _enterBasedOn(RelatedNode doc, BasedOnOption option) async {
    await pushPage<void>(
      context,
      AppRoutes.newDocument(option.type, basedOn: doc.id),
    );
    if (mounted) ref.invalidate(docRelatedProvider(widget.panelKey));
  }

  /// The tree or the empty tab has appeared: the keyboard that the panel asked
  /// for while it was loading goes into it.
  void _takeScopeKeyboard({required bool empty}) {
    _empty = empty;
    WidgetsBinding.instance.addPostFrameCallback((_) => _onScopeFocus());
  }

  /// A document with no related documents: the text and, if it has «Ввести на
  /// підставі» kinds, a button with them (the same flow as «⋮»).
  Widget _emptyTab() => Consumer(
    builder: (context, ref, _) {
      final entries = widget.basedOnEntries?.call(ref) ?? const [];
      // The kinds arrive after the tree, so the button that appears with them
      // takes the keyboard that the panel asked for.
      if (entries.isNotEmpty) {
        WidgetsBinding.instance.addPostFrameCallback((_) => _onScopeFocus());
      }
      return PanelMessage(
        key: const Key('panel-no-related'),
        text: RelatedView.emptyText,
        action: entries.isEmpty
            ? null
            // The panel's node (Ctrl+Shift+D, «⋮ → Структура
            // підпорядкованості») passes the keyboard to the button; its own
            // key handler here replaces the table's handler that the node had.
            : Focus(
                focusNode: widget.focusNode,
                skipTraversal: true,
                onKeyEvent: (_, _) => KeyEventResult.ignored,
                onFocusChange: (focused) {
                  if (focused) _basedOnFocus.requestFocus();
                },
                child: EntryMenuButton(
                  key: const Key('related-based-on'),
                  id: 'related-based-on',
                  label: RelatedView.basedOnLabel,
                  icon: DsIcons.basedOn,
                  entries: entries,
                  focusNode: _basedOnFocus,
                ),
              ),
      );
    },
  );
}

/// «Історія версій»: the versions with their authors and changes. A version
/// opens read-only with «Що змінилося» and can be compared with the current or
/// another one; «Відновити цю версію…» makes a new version with its content.
class VersionsView extends ConsumerWidget {
  const VersionsView({
    super.key,
    required this.panelKey,
    this.doc,
    this.onRestored,
  });

  final PanelKey panelKey;

  /// The document in the form (the current version, unsaved changes).
  final PanelDoc? doc;
  final ValueChanged<Document>? onRestored;

  /// `ui.prefs` key of «Приховати перепроведення без змін».
  static const hidePrefKey = 'docForm.versions.hideUnchanged';

  Future<void> _restore(
    BuildContext context,
    WidgetRef ref,
    HistoryVersion v,
    int current,
  ) async {
    final ok = await confirmRestoreVersion(
      context,
      version: v,
      nextVersion: current + 1,
      reposts: doc?.posted ?? false,
    );
    if (!ok || !context.mounted) return;
    try {
      final restored = await ref
          .read(historyApiProvider)
          .docRestoreVersion(
            panelKey.id,
            version: v.version,
            expectedVersion: current,
          );
      onRestored?.call(restored);
      if (!context.mounted) return;
      ref.invalidate(docVersionsProvider(panelKey));
      showSnack(
        context,
        'Відновлено вміст версії ${v.version}: нова версія '
        '${restored.version}',
      );
    } on Object catch (e) {
      if (context.mounted) showErrorSnack(context, e);
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final value = ref.watch(docVersionsProvider(panelKey));
    final d = doc;
    final meta = d == null
        ? null
        : ref.watch(documentTypeProvider(d.type)).value;
    String tableLabel(String code) =>
        meta?.tables.where((t) => t.name == code).firstOrNull?.label ?? code;
    return AsyncView<List<DocVersion>>(
      value: value,
      compact: true,
      onRetry: () => ref.invalidate(docVersionsProvider(panelKey)),
      data: (list) {
        final versions = [
          for (final v in list)
            HistoryVersion.fromDoc(
              v,
              status: docStatusLook(
                v.status,
                postable: meta?.postable ?? true,
              ).label,
            ),
        ];
        final latest = versions.fold<int>(
          0,
          (m, v) => v.version > m ? v.version : m,
        );
        final current = d != null && d.version > 0 ? d.version : latest;
        return VersionHistoryTable(
          versions: versions,
          currentVersion: current,
          showStatus: true,
          hidePrefKey: hidePrefKey,
          tableLabel: tableLabel,
          onOpen: (v) => showAppDialog<void>(
            context,
            builder: (_) => VersionSnapshotDialog(
              docId: panelKey.id,
              version: v.version,
              info: v,
            ),
          ),
          onCompare: (from, to) => showAppDialog<void>(
            context,
            builder: (_) => VersionCompareDialog(
              title: to == null
                  ? 'Версія ${from.version} і поточна версія $current'
                  : 'Версії ${from.version} і $to',
              tabs: [
                CompareTab(
                  label: 'Зміни',
                  load: () => ref
                      .read(historyApiProvider)
                      .docDiff(panelKey.id, from: from.version, to: to),
                ),
              ],
            ),
          ),
          onRestore: onRestored == null && d == null
              ? null
              : (v) => _restore(context, ref, v, current),
          restoreBlocked: (_) => d == null
              ? null
              : d.dirty
              ? 'Спершу запишіть або скасуйте зміни'
              : d.deletionMark
              ? 'Спершу зніміть позначку на вилучення'
              : null,
          // Pushed over the form, so «←» in «Журнал змін» returns to it.
          onJournal: () => unawaited(
            context.push<Object?>(
              AppRoutes.auditJournal(
                entity: AuditEntity.document.wire,
                entityId: panelKey.id,
              ),
            ),
          ),
        );
      },
    );
  }
}

final _versionSnapshotProvider = FutureProvider.autoDispose
    .family<Document, ({String id, int version})>(
      (ref, key) => ref.watch(apiProvider).docVersion(key.id, key.version),
    );

/// A saved version, read-only: «Вміст» and «Що змінилося» against the
/// previous version.
class VersionSnapshotDialog extends ConsumerWidget {
  const VersionSnapshotDialog({
    super.key,
    required this.docId,
    required this.version,
    this.info,
  });

  final String docId;
  final int version;

  /// The history row (author, time) for the title.
  final HistoryVersion? info;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final key = (id: docId, version: version);
    final snapshot = ref.watch(_versionSnapshotProvider(key));
    final i = info;
    final title = i == null
        ? 'Версія $version (лише перегляд)'
        : 'Версія $version від ${Fmt.dateTime(i.changedAt)} — '
              '${i.userName} (лише перегляд)';
    return AppTabController(
      length: 2,
      child: AppDialog(
        key: const Key('version-snapshot'),
        title: title,
        size: DialogSize.large,
        dismiss: DialogDismiss.close,
        closeButton: true,
        scrollable: false,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const AppTabBar(
              tabs: [
                AppTab('Вміст', key: Key('snapshot-tab-content')),
                AppTab('Що змінилося', key: Key('snapshot-tab-diff')),
              ],
            ),
            Expanded(
              child: AppTabView(
                children: [
                  snapshot.when(
                    loading: () => const LoadingIndicator(),
                    error: (e, _) => ErrorPanel(
                      error: e,
                      onRetry: () =>
                          ref.invalidate(_versionSnapshotProvider(key)),
                    ),
                    data: (doc) => _SnapshotBody(doc: doc),
                  ),
                  version <= 1
                      ? const PanelMessage(
                          key: Key('snapshot-first'),
                          text:
                              'Перша версія документа: порівнювати нема з чим',
                        )
                      : _SnapshotDiff(docId: docId, version: version),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

final _snapshotDiffProvider = FutureProvider.autoDispose
    .family<DiffResult, ({String id, int version})>(
      (ref, key) => ref
          .watch(historyApiProvider)
          .docDiff(key.id, from: key.version - 1, to: key.version),
    );

/// «Що змінилося»: the diff of version N − 1 → N.
class _SnapshotDiff extends ConsumerWidget {
  const _SnapshotDiff({required this.docId, required this.version});

  final String docId;
  final int version;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final key = (id: docId, version: version);
    return AsyncView<DiffResult>(
      value: ref.watch(_snapshotDiffProvider(key)),
      onRetry: () => ref.invalidate(_snapshotDiffProvider(key)),
      data: (diff) => DiffView(diff: diff),
    );
  }
}

class _SnapshotBody extends ConsumerWidget {
  const _SnapshotBody({required this.doc});

  final Document doc;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final meta = ref.watch(documentTypeProvider(doc.type)).value;
    final headerFields = meta?.fields ?? const <FieldMeta>[];
    return ListView(
      children: [
        KeyValueList(
          layout: KeyValueLayout.wrap,
          items: [
            KeyValue(DocNumber.label, doc.number ?? '—'),
            KeyValue('Дата', Fmt.date(doc.date)),
            KeyValue('Стан', doc.status.label),
            for (final f in headerFields)
              KeyValue(f.label, displayFieldValue(f, doc.header)),
            if (doc.comment.isNotEmpty) KeyValue('Коментар', doc.comment),
          ],
        ),
        for (final t in meta?.tables ?? const <TableMeta>[]) ...[
          const SizedBox(height: 16),
          Text(t.label, style: SectionTitle.styleOf(context, minor: true)),
          const SizedBox(height: 4),
          DenseTable<Map<String, Object?>>(
            semanticsId: 'version.${t.name}',
            rows: doc.rows(t.name),
            maxVisibleRows: doc.rows(t.name).length,
            columns: [
              for (final f in t.fields)
                GridColumn(
                  id: f.name,
                  role: roleOfField(f),
                  label: f.label,
                  value: (r) => displayFieldValue(f, r),
                  // The amount of a row on its card, as the table part of
                  // the form shows it: the last amount, not the last number.
                  card: f == _lastAmountOf(t.fields)
                      ? RowCardPlace.amount
                      : null,
                ),
            ],
          ),
        ],
        if (doc.totals.isNotEmpty) ...[
          const SizedBox(height: 12),
          KeyValueList(
            layout: KeyValueLayout.wrap,
            items: [
              for (final t in documentTotals(doc, meta: meta))
                KeyValue(t.label, t.text),
            ],
          ),
        ],
      ],
    );
  }
}

/// The field that a collapsed card of a row of [fields] shows as its amount:
/// the last amount (`FieldKind.amount`), as on the cards of the form's table
/// part ([RowCardSpec.of]), not the last number (a rate, a quantity).
FieldMeta? _lastAmountOf(List<FieldMeta> fields) =>
    fields.where((f) => f.kind == FieldKind.amount).lastOrNull;
