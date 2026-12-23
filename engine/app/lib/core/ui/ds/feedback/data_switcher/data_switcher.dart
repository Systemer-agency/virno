import 'package:material_ui/material_ui.dart';

/// The place where the data replace what was there before: the loading spinner,
/// an error, the data. A new [state] replaces the old one immediately, in the
/// same frame, without a fade: the server answers in tens of milliseconds and
/// the data simply appear, as a click expects. A new [state] is a new subtree
/// (the data do not take over the element of the placeholder); the same [state]
/// with a new [child] is an ordinary rebuild, so data that change keep their
/// element, focus and scroll position.
///
/// The loading placeholder is removed in the very frame in which the data
/// arrive, so a `LoadingIndicator` gives the keys typed while the page loaded
/// to the page immediately (`TypedWhileLoading`).
class DsDataSwitcher extends StatelessWidget {
  const DsDataSwitcher({super.key, required this.state, required this.child});

  /// What [child] shows: `loading`, `error`, `data`.
  final Object state;
  final Widget child;

  @override
  Widget build(BuildContext context) =>
      KeyedSubtree(key: ValueKey<Object>(state), child: child);
}
