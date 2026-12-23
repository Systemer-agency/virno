import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/format/search_text.dart';
import '../../../../core/models/models.dart';
import '../../../../core/models/sections.dart';
import '../../../../core/ui/ds/ds.dart';

// --- «Створити» in the journal of all types ------------------------------------

/// A group of [CreateTypeDialog]: the document types of one section.
typedef CreateTypeGroup = ({String label, List<DocumentTypeMeta> types});

/// The document types that «Створити (Ins)» offers in the journal of all types,
/// grouped by the organization's sections in navigation order (a flat list of
/// about 40 types would also offer production documents to a trade organization
/// with production switched off). A type is offered in the first section that
/// contains it; sections and items hidden by the activity profile are left out,
/// and service types (`system`) are never offered. Without [sections] (they
/// failed to load) there is one group of all editable types.
List<CreateTypeGroup> createTypeGroups(
  List<DocumentTypeMeta> types,
  List<SectionInfo>? sections,
) {
  final editable = {
    for (final t in types)
      if (t.editable) t.code: t,
  };
  if (sections == null) {
    return [(label: 'Усі види', types: editable.values.toList())];
  }
  final seen = <String>{};
  return [
    for (final s in sections)
      if (s.visible)
        if ([
              for (final i in s.items)
                if (i.kind == MenuItemKind.document &&
                    i.visible &&
                    // The user may create it (`create: false` without the
                    // right).
                    i.create &&
                    editable.containsKey(i.code) &&
                    seen.add(i.code))
                  editable[i.code]!,
            ]
            case final list when list.isNotEmpty)
          (label: s.label, types: list),
  ];
}

/// How well [t] matches the search text [query] of [CreateTypeDialog]: `null`
/// means no match; otherwise the rank, and lower is better («пн» must not
/// highlight «Поліпшення необоротних активів» (ПНА) before «Податкова накладна»
/// (ПН) just because ОЗ come before ПДВ in the menu). A one-word query is first
/// compared with the number prefix («ПН-» → «пн») and with the initials of the
/// name («Податкова накладна» → «пн»): 0 if the prefix is the query, 1 if the
/// initials are the query, 2 / 3 if the prefix / the initials start with it, 4
/// / 5 if the prefix / the initials contain it («ВПН» for «пн»). Then, for any
/// query: 6 if every word starts a word of the name, 7 if every word is a part
/// of the name.
int? createTypeRank(DocumentTypeMeta t, String query) {
  final q = searchFold(query.trim());
  if (q.isEmpty) return 0;
  final words = q.split(RegExp(r'\s+'));
  final labelWords = searchFold(t.label)
      .split(RegExp(r'[\s\-–—«»"(),.]+'))
      .where((w) => w.isNotEmpty)
      .toList();
  if (words.length == 1) {
    final key = q.replaceAll(RegExp(r'[\-–—]'), '');
    if (key.isNotEmpty) {
      final prefix = t.numberPrefix.toLowerCase().replaceAll(
        RegExp(r'[^\p{L}\p{N}]', unicode: true),
        '',
      );
      final initials = [for (final w in labelWords) w[0]].join();
      if (prefix.isNotEmpty && prefix == key) return 0;
      if (initials == key) return 1;
      if (prefix.startsWith(key)) return 2;
      if (initials.startsWith(key)) return 3;
      if (prefix.contains(key)) return 4;
      if (initials.contains(key)) return 5;
    }
  }
  if (words.every((w) => labelWords.any((l) => l.startsWith(w)))) return 6;
  final label = searchFold(t.label);
  if (words.every(label.contains)) return 7;
  return null;
}

/// Whether [t] matches the search text [query] of [CreateTypeDialog]
/// (see [createTypeRank]).
bool matchesCreateType(DocumentTypeMeta t, String query) =>
    createTypeRank(t, query) != null;

/// Index in the flat menu-order list [types] of the best match of [query]
/// (the lowest [createTypeRank], the first in menu order among equals):
/// the type Enter creates right after typing.
int bestCreateTypeIndex(List<DocumentTypeMeta> types, String query) {
  var best = 0;
  int? bestRank;
  for (var i = 0; i < types.length; i++) {
    final r = createTypeRank(types[i], query);
    if (r != null && (bestRank == null || r < bestRank)) {
      best = i;
      bestRank = r;
    }
  }
  return best;
}

/// «Вид документа» of «Створити (Ins)»: type-ahead search over the types
/// grouped by section. Typing highlights the best match
/// ([bestCreateTypeIndex]), ↓ / ↑ move the highlight, Enter creates the
/// highlighted type, Esc closes.
class CreateTypeDialog extends StatefulWidget {
  const CreateTypeDialog({super.key, required this.groups});

  final List<CreateTypeGroup> groups;

  @override
  State<CreateTypeDialog> createState() => _CreateTypeDialogState();
}

class _CreateTypeDialogState extends State<CreateTypeDialog> {
  final _query = TextEditingController();
  final _keys = <String, GlobalKey>{};
  int _highlight = 0;

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  List<CreateTypeGroup> get _filtered => [
    for (final g in widget.groups)
      if (g.types.where((t) => matchesCreateType(t, _query.text)).toList()
          case final list when list.isNotEmpty)
        (label: g.label, types: list),
  ];

  void _move(int delta, int count) {
    if (count == 0) return;
    setState(() => _highlight = (_highlight + delta).clamp(0, count - 1));
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final flat = [for (final g in _filtered) ...g.types];
      if (_highlight >= flat.length) return;
      final ctx = _keys[flat[_highlight].code]?.currentContext;
      if (ctx != null) {
        unawaited(
          Scrollable.ensureVisible(
            ctx,
            alignmentPolicy: delta > 0
                ? ScrollPositionAlignmentPolicy.keepVisibleAtEnd
                : ScrollPositionAlignmentPolicy.keepVisibleAtStart,
          ),
        );
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final groups = _filtered;
    final flat = [for (final g in groups) ...g.types];
    final highlighted = flat.isEmpty
        ? null
        : flat[_highlight.clamp(0, flat.length - 1)];
    return AppDialog(
      key: const Key('create-type-dialog'),
      title: 'Вид документа',
      dismiss: DialogDismiss.none,
      padded: false,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: DsDialog.padding),
            child: CallbackShortcuts(
              bindings: {
                const SingleActivator(LogicalKeyboardKey.arrowDown): () =>
                    _move(1, flat.length),
                const SingleActivator(LogicalKeyboardKey.arrowUp): () =>
                    _move(-1, flat.length),
              },
              child: DsSearchField(
                key: const Key('create-type-search'),
                controller: _query,
                autofocus: true,
                hint: 'Почніть набирати назву виду',
                // Highlight the best match, not the first in menu order.
                onChanged: (_) => setState(
                  () => _highlight = bestCreateTypeIndex([
                    for (final g in _filtered) ...g.types,
                  ], _query.text),
                ),
                onSubmitted: (_) {
                  if (highlighted != null) {
                    Navigator.of(context).pop(highlighted);
                  }
                },
              ),
            ),
          ),
          const SizedBox(height: DsSpace.md),
          if (flat.isEmpty)
            Padding(
              key: const Key('create-type-empty'),
              padding: const EdgeInsets.symmetric(
                horizontal: DsDialog.padding,
                vertical: DsSpace.md,
              ),
              child: Text(
                'Немає виду документа «${_query.text.trim()}»',
                style: DsText.muted(context),
              ),
            ),
          for (final g in groups) ...[
            if (groups.length > 1 || widget.groups.length > 1)
              DrillMenuHeading(g.label),
            for (final t in g.types)
              KeyedSubtree(
                key: _keys.putIfAbsent(t.code, GlobalKey.new),
                child: DrillMenuEntry(
                  key: ValueKey('create-type:${t.code}'),
                  label: t.label,
                  highlighted: identical(t, highlighted),
                  onPressed: () => Navigator.of(context).pop(t),
                ),
              ),
          ],
        ],
      ),
    );
  }
}
