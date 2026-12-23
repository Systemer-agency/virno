/// Desktop has no DOM, so there is nothing to keep (see
/// `semantics_focus_keeper.dart`).
abstract final class SemanticsFocusKeeper {
  static void install() {}

  /// Whether the text of a key typed now goes to a text field of the page:
  /// always true on the desktop, where the text comes from the platform.
  static bool get textFieldHasFocus => true;

  /// The field whose text input has the DOM focus: unknown on the desktop,
  /// which has no DOM.
  static String? get focusedFieldId => null;
}
