import 'package:material_ui/material_ui.dart';

/// Opens the one search of the program («Пошук і команди», Ctrl+K) from a page
/// under the shell, so a page needs no search field of its own: a section page
/// opens it with the letter typed on the page, or by Ctrl+F.
///
/// The shell puts it over its page. A page shown without the shell finds none,
/// and [show] does nothing.
class AppSearch extends InheritedWidget {
  const AppSearch({super.key, required this.onOpen, required super.child});

  /// Opens the search with [typed] already in its field.
  final void Function(String typed) onOpen;

  static void show(BuildContext context, {String typed = ''}) =>
      context.getInheritedWidgetOfExactType<AppSearch>()?.onOpen(typed);

  @override
  bool updateShouldNotify(AppSearch old) => false;
}
