/// Semantics identifiers: the single locator shared by a widget test
/// (`find.bySemanticsIdentifier`), an `integration_test` on a real build and
/// Playwright on the web (`[flt-semantics-identifier=…]`). An identifier is
/// part of the contract, like a key.
library;

import 'package:flutter/widgets.dart';

/// Wraps [child] in its own node of the semantics tree with the identifier
/// [id], or returns [child] itself when [id] is `null`. The node is a
/// container, so the identifier is never merged into a neighbour (a label, a
/// parent button).
Widget withSemanticsId(String? id, Widget child) => id == null
    ? child
    : Semantics(identifier: id, container: true, child: child);

/// The string of a `Key('…')`; `null` if there is no key or it is of another
/// kind.
String? keyName(Key? key) => key is ValueKey<String> ? key.value : null;

/// `action:<key>` for a design-system button with the key [key]. `null` without
/// a text key, and for `action-<id>`, because the button of an `AppAction` gets
/// `action:<id>` from `ActionButtons`, one identifier per button.
String? actionIdOf(Key? key) => switch (keyName(key)) {
  final name? when !name.startsWith('action-') => 'action:$name',
  _ => null,
};

/// `<kind>:<key>` of a component with a text key (`tab:<key>`,
/// `status:<key>`); `null` without one.
String? keyedId(String kind, Key? key) => switch (keyName(key)) {
  final name? => '$kind:$name',
  null => null,
};

/// Gives [button], a Material button built in place with a text key, the
/// identifier `action:<key>` ([actionIdOf]); returns [button] itself if there
/// is no identifier. The buttons of the design system set their identifier
/// themselves.
Widget keyedAction(Widget button) =>
    withSemanticsId(actionIdOf(button.key), button);

/// `option:<value>` for an option of a choice (an entry of an open list, a
/// radio button), built from the wire value of the option (`FIFO`, `2026`,
/// `true`), so the identifier does not change with the label. An option without
/// a value («—») is `option:null`; a value that is not a text, a number, a flag
/// or an enum has no identifier. Unique within its list or radio group.
String? optionIdOf(Object? value) => switch (value) {
  null => 'option:null',
  final String v => v.isEmpty ? null : 'option:$v',
  final num v => 'option:$v',
  final bool v => 'option:$v',
  final Enum v => 'option:${v.name}',
  _ => null,
};

/// `status:<group>.<key>` for one figure in a group of figures (a total of a
/// totals strip, a pair of a summary), or `status:<key>` without a group;
/// `null` without a key. The node holds the caption and the value of the
/// figure, so a script reads both at one address.
String? figureIdOf(String? group, String? key) => switch ((group, key)) {
  (_, null) => null,
  (null, final key?) => 'status:$key',
  (final group?, final key?) => 'status:$group.$key',
};

/// Wraps [value], the widget that shows the value of a figure, in the node [id]
/// (`status:totals.vat`), which reports the [caption] and then the value: a
/// script reads «ПДВ\n200,00» at one address, and a screen reader announces the
/// caption with its value. Without an [id] it returns [value] itself. Remove
/// the caption widget from the semantics tree with [figureCaption], or it would
/// be read twice.
Widget figureNode(String? id, String caption, Widget value) => id == null
    ? value
    : Semantics(identifier: id, container: true, label: caption, child: value);

/// The [caption] widget of a figure whose node already reports the caption
/// ([figureNode]).
Widget figureCaption(String? id, Widget caption) =>
    id == null ? caption : ExcludeSemantics(child: caption);

/// Wraps [child] as the group `status:<id>` of figures: a separate node whose
/// children keep their nodes. Without an [id] it returns [child] itself.
Widget figureGroup(String? id, Widget child) => id == null
    ? child
    : Semantics(
        identifier: 'status:$id',
        container: true,
        explicitChildNodes: true,
        child: child,
      );
