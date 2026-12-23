import 'package:flutter/widgets.dart';

/// The node the keyboard reaches first under [root], where a form, a wizard
/// step or a dialog puts the focus when it opens.
///
/// It is not always the first node in tree order: a group of radio buttons is
/// one Tab stop (the chosen button, by the traversal policy of `RadioGroup`),
/// and an ordered group starts where its order says. So the first node in tree
/// order only identifies the traversal group to ask: that group's policy sorts
/// its nodes, and the first of them is the answer. `null` if nothing under
/// [root] can take the focus now.
FocusNode? firstTraversalNode(FocusNode root) {
  final nodes = root.traversalDescendants.toList();
  final first = nodes.firstOrNull;
  final context = first?.context;
  if (first == null || context == null) return first;
  final policy = FocusTraversalGroup.maybeOf(context);
  if (policy == null) return first;
  final group = [
    for (final n in nodes)
      if (n.context case final c? when FocusTraversalGroup.maybeOf(c) == policy)
        n,
  ];
  if (group.length < 2) return first;
  return _Order().of(policy, group, root).firstOrNull ?? first;
}

/// Reads the order of a traversal policy: `sortDescendants` is for
/// policies to call.
class _Order extends ReadingOrderTraversalPolicy {
  /// The nodes [group] in the order of [policy].
  Iterable<FocusNode> of(
    FocusTraversalPolicy policy,
    List<FocusNode> group,
    FocusNode current,
  ) => policy.sortDescendants(group, current);
}
