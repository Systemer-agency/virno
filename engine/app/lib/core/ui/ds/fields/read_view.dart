import 'package:material_ui/material_ui.dart';

/// The read view of a form: what cannot be changed is read, not filled in. A
/// field below it has no box, no input hint and no mark of a required one; only
/// the keyboard outlines it. The form says once, at the top, why it is locked.
class DsReadView extends InheritedWidget {
  const DsReadView({super.key, required this.on, required super.child});

  final bool on;

  static bool of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<DsReadView>()?.on ?? false;

  @override
  bool updateShouldNotify(DsReadView oldWidget) => oldWidget.on != on;
}
