import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/format/formatters.dart';
import '../../../../core/format/search_text.dart';
import '../../../../core/models/models.dart';
import '../../../../core/models/sections.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/input_mode/input_mode.dart';
import '../../../documents/document_status.dart';
import '../workspace_actions/workspace_actions.dart';

/// What the search of a section found in the section itself: an action
/// «Створити», a signal «Потребує уваги» or an entry of the index.
sealed class SectionHit {
  const SectionHit();

  String get label;

  /// Where it is, as shown to the user («Створити», «Звіти»).
  String get place;
}

final class ActionHit extends SectionHit {
  const ActionHit(this.action, this.place);

  final WorkspaceAction action;

  /// The title of the block of actions.
  @override
  final String place;

  @override
  String get label => action.label;
}

final class SignalHit extends SectionHit {
  const SignalHit(this.signal);

  final SignalInfo signal;

  @override
  String get label => signal.label;

  @override
  String get place => 'Потребує уваги';
}

final class ItemHit extends SectionHit {
  const ItemHit(this.item, this.group);

  final SectionItem item;
  final String group;

  @override
  String get label => item.label;

  @override
  String get place => group;
}

/// The section entries that match [query], best first (`searchRanked`: exact
/// name → prefix → every word → word prefixes → letters in order). A blank
/// query finds nothing.
List<SectionHit> sectionHits(
  SectionInfo section,
  List<WorkspaceAction> actions,
  List<SignalInfo> signals,
  String query,
) {
  if (query.trim().isEmpty) return const [];
  final all = <SectionHit>[
    for (final a in actions) ActionHit(a, workspaceActionsVerb(actions)),
    for (final s in signals) SignalHit(s),
    for (final p in section.parts)
      for (final g in p.groups)
        for (final i in g.items)
          ItemHit(i, p == section ? g.label : '${p.label} · ${g.label}'),
  ];
  return searchRanked(
    all,
    query,
    (h) => h.label,
    alsoOf: (h) => [
      if (h case ActionHit(:final action) when action.hint != null)
        action.hint!,
      if (h case ItemHit(:final item) when item.hint != null) item.hint!,
    ],
  );
}

/// A section's search field: «Знайти в розділі «Продаж»». The section name is
/// in quotes because the client does not inflect names into grammatical cases.
///
/// The results ([panel]) appear under the field in a layer over the page
/// (`OverlayPortal`), not in its place, so the page keeps its tree while the
/// user types. On the web, a text field whose ancestors change gets a new
/// engine element, and letters typed meanwhile would be lost («акт» would
/// become «т» when the blocks give way to the results).
///
/// [compact] (a phone): the results take the field's width (the whole page) and
/// the height down to the on-screen keyboard, never under it.
class SectionSearchField extends StatefulWidget {
  const SectionSearchField({
    super.key,
    required this.sectionLabel,
    required this.controller,
    required this.focusNode,
    required this.onChanged,
    required this.onSubmitted,
    required this.onClear,
    this.results,
    this.panel,
    this.compact = false,
  });

  final String sectionLabel;
  final TextEditingController controller;
  final FocusNode focusNode;
  final ValueChanged<String> onChanged;
  final ValueChanged<String> onSubmitted;
  final VoidCallback onClear;

  /// The focus node of the first result: ↓ moves there.
  final FocusNode? results;

  /// The results under the field; `null` if none are shown.
  final Widget? panel;

  /// The results over the width of the field, above the keyboard.
  final bool compact;

  @override
  State<SectionSearchField> createState() => _SectionSearchFieldState();
}

class _SectionSearchFieldState extends State<SectionSearchField> {
  final _link = LayerLink();
  final _portal = OverlayPortalController();

  @override
  void initState() {
    super.initState();
    _showResults();
  }

  @override
  void didUpdateWidget(SectionSearchField old) {
    super.didUpdateWidget(old);
    if ((old.panel == null) != (widget.panel == null)) _showResults();
  }

  /// The results layer exists only while there are results. A shown layer is a
  /// semantics-tree node over the whole page even when empty (the deferred box
  /// of `OverlayPortal` takes the size of the overlay): on the web, that is an
  /// empty element over every block of the page that catches the pointer, and a
  /// script saw every button under it as covered. The layer is shown and hidden
  /// after the frame, not while the page is laying itself out (the field sits
  /// in a `LayoutBuilder`). The field keeps its element either way, because the
  /// layer is not one of its ancestors.
  void _showResults() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final want = widget.panel != null;
      if (want == _portal.isShowing) return;
      want ? _portal.show() : _portal.hide();
    });
  }

  Widget _overlay(BuildContext context) {
    final panel = widget.panel;
    if (panel == null) return const SizedBox.shrink();
    final window = MediaQuery.sizeOf(context);
    final compact = widget.compact;
    // The field as it was laid out: the results take its width on a phone and
    // end above the keyboard of the screen.
    final field = this.context.findRenderObject();
    final box = field is RenderBox && field.hasSize ? field : null;
    final fieldWidth = box?.size.width ?? DsWorkspace.searchResultsWidth;
    final fieldBottom = box == null
        ? 0.0
        : box.localToGlobal(Offset(0, box.size.height)).dy;
    final keyboard = MediaQuery.viewInsetsOf(context).bottom;
    final room =
        window.height - keyboard - fieldBottom - DsSpace.xs - DsPage.gutter;
    final maxHeight = compact
        ? room.clamp(DsWorkspace.touchRow * 2, window.height)
        : window.height * 0.6;
    return Positioned(
      left: 0,
      top: 0,
      child: CompositedTransformFollower(
        link: _link,
        showWhenUnlinked: false,
        targetAnchor: compact ? Alignment.bottomLeft : Alignment.bottomRight,
        followerAnchor: compact ? Alignment.topLeft : Alignment.topRight,
        offset: const Offset(0, DsSpace.xs),
        child: SizedBox(
          width: compact ? fieldWidth : DsWorkspace.searchResultsWidth,
          child: ConstrainedBox(
            constraints: BoxConstraints(maxHeight: maxHeight.toDouble()),
            child: Card(
              margin: EdgeInsets.zero,
              shape: RoundedRectangleBorder(
                borderRadius: BorderRadius.circular(
                  DsShape.of(context).radiusCard,
                ),
                side: DsShape.of(context)
                    .overlaySide(Theme.of(context).colorScheme),
              ),
              clipBehavior: Clip.antiAlias,
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(DsSpace.lg),
                child: panel,
              ),
            ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => CompositedTransformTarget(
    link: _link,
    child: OverlayPortal(
      controller: _portal,
      overlayChildBuilder: _overlay,
      child: DsSearchField(
        key: const Key('ws-search'),
        controller: widget.controller,
        focusNode: widget.focusNode,
        hint: 'Знайти в розділі «${widget.sectionLabel}»',
        selectAllOnFocus: false,
        onChanged: widget.onChanged,
        onSubmitted: widget.onSubmitted,
        // Always present: a text field whose node gains a child (the button) on
        // the first letter also gets a new web engine element.
        onClear: widget.onClear,
        list: widget.results,
        // A finger's height at the top of a phone page.
        tall: widget.compact,
      ),
    ),
  );
}

/// A section's search results under its field, in two groups: «У розділі»
/// (actions, signals and index entries, found by the client immediately) and
/// «Документи» (up to five section documents by number or counterparty, from
/// the server after a pause). ↑ ↓ move between them, Enter opens; «Показати всі
/// документи» opens the section's journal.
class SectionSearchResults extends ConsumerWidget {
  const SectionSearchResults({
    super.key,
    required this.hits,
    required this.documents,
    required this.focusOf,
    required this.onHit,
    required this.onDocument,
    required this.onAllDocuments,
    this.compact = false,
  });

  final List<SectionHit> hits;

  /// The documents found; `null` if the section has no journals.
  final AsyncValue<List<DocListItem>>? documents;

  /// The focus node of result [i] (the hits first, then the documents).
  final FocusNode Function(int i) focusOf;
  final ValueChanged<SectionHit> onHit;
  final ValueChanged<DocListItem> onDocument;
  final VoidCallback onAllDocuments;

  /// On a phone, a result's place goes under its name, not beside it.
  final bool compact;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final recorded = ref.watch(recordedTypesProvider);
    final docs = documents;
    final found = docs?.value ?? const <DocListItem>[];
    return ArrowFocus(
      order: ArrowFocusOrder.reading,
      child: Column(
        key: const Key('ws-search-results'),
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const SectionTitle('У розділі'),
          const SizedBox(height: DsSpace.xs),
          if (hits.isEmpty)
            Text(
              'У розділі нічого не знайдено',
              key: const Key('ws-search-none'),
              style: DsText.captionMuted(context),
            ),
          for (final (i, h) in hits.indexed)
            _ResultRow(
              key: Key('ws-search-hit-$i'),
              focusNode: focusOf(i),
              title: h.label,
              subtitle: h.place,
              stacked: compact,
              onOpen: () => onHit(h),
            ),
          if (docs != null) ...[
            const SizedBox(height: DsSpace.xl),
            Row(
              children: [
                const Expanded(child: SectionTitle('Документи')),
                keyedAction(
                  TextButton(
                    key: const Key('ws-search-all-documents'),
                    onPressed: onAllDocuments,
                    child: const Text('Показати всі документи'),
                  ),
                ),
              ],
            ),
            if (docs.isLoading)
              // A small spinner only past the threshold of loading.
              const Align(
                alignment: AlignmentDirectional.centerStart,
                child: DsLoadingDelay(child: DsSpinner()),
              ),
            const SizedBox(height: DsSpace.xs),
            if (docs.hasError)
              Text(
                'Не вдалося знайти документи',
                style: DsText.captionMuted(context),
              )
            else if (!docs.isLoading && found.isEmpty)
              Text(
                'Документів за цим пошуком немає',
                key: const Key('ws-search-no-documents'),
                style: DsText.captionMuted(context),
              ),
            for (final (j, d) in found.indexed)
              _ResultRow(
                key: Key('ws-search-doc-$j'),
                focusNode: focusOf(hits.length + j),
                leading: DocStatusBadge(
                  status: d.status,
                  deletionMark: d.deletionMark,
                  postable: !recorded.contains(d.type),
                  iconOnly: true,
                ),
                title: '${d.typeLabel} ${d.number} від ${Fmt.date(d.date)}',
                subtitle: [
                  if (d.counterparty case final c? when c.isNotEmpty) c,
                  if (d.total != null) Fmt.amountIn(d.total, d.currency),
                ].join(' · '),
                stacked: compact,
                onOpen: () => onDocument(d),
              ),
          ],
        ],
      ),
    );
  }
}

class _ResultRow extends StatelessWidget {
  const _ResultRow({
    super.key,
    required this.focusNode,
    required this.title,
    required this.subtitle,
    required this.onOpen,
    this.leading,
    this.stacked = false,
  });

  final FocusNode focusNode;
  final String title;
  final String subtitle;
  final VoidCallback onOpen;
  final Widget? leading;

  /// The subtitle under the title (a phone), not at the right end.
  final bool stacked;

  @override
  Widget build(BuildContext context) {
    final touch = InputModeScope.of(context) == InputMode.touch;
    final sub = Text(subtitle, style: DsText.captionMuted(context));
    return InkWell(
      focusNode: focusNode,
      onTap: onOpen,
      borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      child: ConstrainedBox(
        // A finger gets a row sized for it.
        constraints: BoxConstraints(
          minHeight: touch ? DsWorkspace.touchRow : 0,
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: DsSpace.sm,
            vertical: DsSpace.xs,
          ),
          child: Row(
            children: [
              if (leading != null) ...[
                leading!,
                const SizedBox(width: DsSpace.md),
              ],
              if (stacked)
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
                    children: [Text(title), if (subtitle.isNotEmpty) sub],
                  ),
                )
              else ...[
                Expanded(child: Text(title)),
                const SizedBox(width: DsSpace.md),
                sub,
              ],
            ],
          ),
        ),
      ),
    );
  }
}
