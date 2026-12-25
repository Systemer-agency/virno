import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

/// The room the shell keeps for its own buttons at the top end of the page (the
/// panel of a module, «Повідомити про проблему», «⋮»). The title bar of the page
/// under them (`PageFrame`) leaves this width free, so the buttons lie on the
/// line of the title and take no line of their own.
///
/// A page inside a page has the corner of its own: none ([PageCorner.none]).
class PageCorner extends InheritedNotifier<ValueListenable<double>> {
  const PageCorner({
    super.key,
    required ValueListenable<double> width,
    required super.child,
  }) : super(notifier: width);

  /// A place whose top end has no buttons of the shell.
  const PageCorner.none({super.key, required super.child})
    : super(notifier: null);

  /// The width to leave free at the end of the title bar; 0 outside the shell.
  static double widthOf(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<PageCorner>()
          ?.notifier
          ?.value ??
      0;
}
