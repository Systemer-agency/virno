import 'package:flutter/widgets.dart';

/// Parts of an area that Tab goes through in a fixed order, not by the geometry
/// of their nodes.
///
/// Flutter's reading order takes a group as a whole by its rectangle, and the
/// rectangle of a scrolling part is as tall as its content, not its viewport. A
/// document header taller than its pane would then share a band with the
/// postings panel under it, and the reading order would put first the part that
/// starts further left: the panel, before the fields (Tab in a saved
/// «Лікарняний» at 1280×700 would go «←» → «Провести» of the panel and on to
/// the menu). [group] holds the parts, [part] gives each its place.
///
/// [fieldsFirst] is for input forms: Enter and Tab go through all the fields
/// first and only then to the buttons (`ActionButtons` and whatever
/// [afterFields] marks), even if a button shares a row with a field (otherwise
/// Enter from «Діє з» goes to «Друк наказу» beside it, and the next Enter
/// prints). The architecture test `test/architecture/fields_first_test.dart`
/// requires this of every screen of `lib/features/` with fields and
/// `ActionButtons`.
abstract final class TabOrder {
  /// The area whose [part]s Tab goes through in order.
  static Widget group(Widget child) =>
      FocusTraversalGroup(policy: OrderedTraversalPolicy(), child: child);

  /// [child] at the place [order] of its [group]. Inside it the nodes keep
  /// their order: the reading order, and the buttons of `ActionButtons`
  /// after the fields ([fieldsFirst]), as on a page.
  static Widget part(double order, Widget child) => FocusTraversalOrder(
    order: NumericFocusOrder(order),
    child: fieldsFirst(child),
  );

  /// A form of input: its fields in reading order, then its buttons
  /// (`ActionButtons`, [afterFields]) in reading order.
  static Widget fieldsFirst(Widget child) => FocusTraversalGroup(
    policy: OrderedTraversalPolicy(),
    child: FocusTraversalOrder(order: const NumericFocusOrder(0), child: child),
  );

  /// Puts a button of a [fieldsFirst] form that is not one of its
  /// `ActionButtons` («Скасувати зміни») after the fields. Outside such a form
  /// it changes nothing.
  static Widget afterFields(Widget child) => FocusTraversalOrder(
    order: const NumericFocusOrder(double.infinity),
    child: child,
  );
}
