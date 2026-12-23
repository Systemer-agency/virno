import '../../../../core/models/models.dart';

/// A row of «Пов'язані документи»: a document, a group of the documents linked
/// to one document by one kind of link («Оплати (2)»), or «ще N…» of a group
/// that the server cut. [RelatedRows.of] builds the tree from the server's
/// [RelatedForest]. The groups are only a way to show the links, not
/// accounting: the client calculates no amounts.
sealed class RelatedRow {
  const RelatedRow({required this.key, required this.doc});

  /// The row's identity in the tree: the path from its root (a document shown
  /// under several documents has a row under each).
  final String key;

  /// The row's document; for a group and «ще N…», the document they are under
  /// (Ins enters a document on it).
  final RelatedNode doc;

  List<RelatedRow> get children;
}

/// The row of a document.
final class RelatedDocRow extends RelatedRow {
  const RelatedDocRow({
    required super.key,
    required super.doc,
    this.children = const [],
  });

  @override
  final List<RelatedRow> children;
}

/// The row of a group of the documents under [doc]: its name and how many
/// documents it has, the ones the server did not send too.
final class RelatedGroupRow extends RelatedRow {
  const RelatedGroupRow({
    required super.key,
    required super.doc,
    required this.group,
    required this.count,
    required this.children,
  });

  final RelatedGroup group;
  final int count;

  @override
  final List<RelatedRow> children;

  /// «Оплати (2)».
  String get label => '${group.label} ($count)';
}

/// «ще N…»: [count] more documents of [group] under [doc], after the
/// first [offset] shown (`links.group.list`).
final class RelatedMoreRow extends RelatedRow {
  const RelatedMoreRow({
    required super.key,
    required super.doc,
    required this.group,
    required this.offset,
    required this.count,
  });

  final RelatedGroup group;
  final int offset;
  final int count;

  @override
  List<RelatedRow> get children => const [];

  String get label => 'ще $count…';
}

/// The documents of a group loaded by «ще N…» and how many are left.
typedef RelatedLoaded = ({List<RelatedNode> children, int more});

/// The rows of «Пов'язані документи» and where each document is shown
/// first.
class RelatedRows {
  RelatedRows._(this.roots, this.firstShow);

  /// Builds the rows of [forest]; [loaded] holds the documents that «ще N…»
  /// brought, keyed by [loadedKey] of the document and the group.
  factory RelatedRows.of(
    RelatedForest forest, {
    Map<String, RelatedLoaded> loaded = const {},
  }) {
    final firstShow = <String, String>{};
    final used = <String>{};

    String unique(String key) {
      var k = key;
      for (var n = 2; !used.add(k); n++) {
        k = '$key~$n';
      }
      return k;
    }

    // The rows under the row of a document (below), and the row of a document
    // with them.
    late final List<RelatedRow> Function(RelatedNode node, String key) children;

    RelatedRow docRow(RelatedNode node, String parentKey) {
      final key = unique(parentKey.isEmpty ? node.id : '$parentKey/${node.id}');
      if (!node.isRepeat) firstShow.putIfAbsent(node.id, () => key);
      return RelatedDocRow(
        key: key,
        doc: node,
        children: node.isRepeat ? const [] : children(node, key),
      );
    }

    // The children of [node] under its row [key]: by groups when they are of
    // two groups or more, else as they are.
    children = (node, key) {
      final byGroup = <RelatedGroup, List<RelatedNode>>{};
      final loose = <RelatedNode>[];
      for (final c in node.children) {
        switch (RelatedGroup.of(c)) {
          case final g?:
            (byGroup[g] ??= []).add(c);
          case null:
            loose.add(c);
        }
      }
      final more = <RelatedGroup, int>{
        for (final m in node.more) m.group: m.count,
      };
      for (final g in more.keys) {
        byGroup.putIfAbsent(g, () => []);
      }
      for (final g in byGroup.keys) {
        if (loaded[loadedKey(node.id, g)] case final page?) {
          byGroup[g] = [...byGroup[g]!, ...page.children];
          more[g] = page.more;
        }
      }
      final grouped = byGroup.length > 1;
      final rows = <RelatedRow>[];
      for (final MapEntry(key: g, value: docs) in byGroup.entries) {
        final left = more[g] ?? 0;
        final groupKey = grouped ? unique('$key/#${_wire(g)}') : key;
        final inGroup = [
          for (final d in docs) docRow(d, groupKey),
          if (left > 0)
            RelatedMoreRow(
              key: unique('$groupKey/#${_wire(g)}…'),
              doc: node,
              group: g,
              offset: docs.length,
              count: left,
            ),
        ];
        if (grouped) {
          rows.add(
            RelatedGroupRow(
              key: groupKey,
              doc: node,
              group: g,
              count: docs.length + left,
              children: inGroup,
            ),
          );
        } else {
          rows.addAll(inGroup);
        }
      }
      for (final d in loose) {
        rows.add(docRow(d, key));
      }
      return rows;
    };

    final roots = [for (final r in forest.roots) docRow(r, '')];
    return RelatedRows._(roots, firstShow);
  }

  final List<RelatedRow> roots;

  /// The key of the row where the document of an id is shown first (not a
  /// repeat).
  final Map<String, String> firstShow;

  /// Every row, top to bottom.
  Iterable<RelatedRow> get all sync* {
    Iterable<RelatedRow> walk(List<RelatedRow> rows) sync* {
      for (final r in rows) {
        yield r;
        yield* walk(r.children);
      }
    }

    yield* walk(roots);
  }

  /// The key of the documents of [group] that «ще N…» loaded under the document
  /// [id].
  static String loadedKey(String id, RelatedGroup group) =>
      '$id|${_wire(group)}';

  static String _wire(RelatedGroup g) => switch (g) {
    LinkGroup(:final kind) => kind.wire,
    SettlementGroup() => 'SETTLEMENT',
  };
}
