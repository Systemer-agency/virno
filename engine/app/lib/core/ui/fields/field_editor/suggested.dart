part of 'field_editor.dart';

/// The value a field suggests when the form focuses it itself (the date of a
/// new document, the name a dialog offers): typed text replaces it, and no
/// typed digit is lost.
///
/// [take] selects it immediately, within the focus event, so characters typed
/// before the next frame replace it too, and input typed while the form loaded
/// (`TypedWhileLoading`) goes over the selection. The web engine then puts the
/// caret at the end of an autofocused field («Нова база» would give «Моє
/// підприємствоМій ТОВ»; «27.11.20262026»). So until the field has selected its
/// value again after the frame, text typed at the end of the untouched value
/// replaces the value as well. The input formatter of the field does this; it
/// runs last among the field's formatters, so input the field does not accept
/// (a letter in a date) is removed earlier and replaces nothing.
class _Suggested extends TextInputFormatter {
  bool _armed = false;

  /// For a field that the form has focused: selects the text of [controller]
  /// now and once more after the frame (while it [keeps] the focus and nothing
  /// was typed); until then, text typed at its end replaces it.
  void take(
    TextEditingController controller, {
    required bool Function() keeps,
  }) {
    final text = controller.text;
    if (text.isEmpty) return;
    controller.selection = TextSelection(
      baseOffset: 0,
      extentOffset: text.length,
    );
    _armed = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_armed) return;
      _armed = false;
      if (!keeps() || controller.text != text) return;
      controller.selection = TextSelection(
        baseOffset: 0,
        extentOffset: text.length,
      );
    });
  }

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    if (!_armed) return newValue;
    _armed = false;
    final old = oldValue.text;
    final atEnd =
        !oldValue.selection.isValid ||
        (oldValue.selection.isCollapsed &&
            oldValue.selection.end == old.length);
    if (!atEnd ||
        newValue.text.length <= old.length ||
        !newValue.text.startsWith(old)) {
      return newValue;
    }
    final typed = newValue.text.substring(old.length);
    return TextEditingValue(
      text: typed,
      selection: TextSelection.collapsed(offset: typed.length),
    );
  }
}
