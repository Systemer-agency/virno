import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../typed_ahead.dart';
import '../../icons/ds_icons.dart';
import '../../tokens/ds_colors.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';
import '../field_button/field_button.dart';
import '../field_style.dart';
import '../../../actions/app_commands.dart';

/// Search box of journals, catalogs, pickers and the command palette.
class DsSearchField extends StatelessWidget {
  const DsSearchField({
    super.key,
    this.controller,
    this.focusNode,
    this.label,
    this.hint,
    this.tooltip,
    this.autofocus = false,
    this.onChanged,
    this.onSubmitted,
    this.onClear,
    this.selectAllOnFocus,
    this.list,
    this.tall = false,
  });

  final TextEditingController? controller;
  final FocusNode? focusNode;
  final String? label;
  final String? hint;

  /// What the tooltip says, when [hint] is a short form of it. Without it the
  /// tooltip repeats [hint].
  final String? tooltip;
  final bool autofocus;

  /// `false` keeps the text and the caret when the field gets the focus, so a
  /// search that opens with letters already typed continues with the next one
  /// instead of replacing them (web and desktop select all by default). `null`
  /// means the platform default.
  final bool? selectAllOnFocus;
  final ValueChanged<String>? onChanged;
  final ValueChanged<String>? onSubmitted;

  /// Shows a clear button at the end while there is a text in the field.
  final VoidCallback? onClear;

  /// The focus of the list the field searches: ↓ and Enter (after
  /// [onSubmitted]) take the focus into it («Поле
  /// пошуку над списком»).
  final FocusNode? list;

  /// At least [DsSize.touchTarget] high: the search a finger opens at the
  /// top of a phone page (the workplace of a section).
  final bool tall;

  @override
  Widget build(BuildContext context) {
    final list = this.list;
    final field = _field(context, list);
    if (list == null) return field;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.arrowDown): list.requestFocus,
      },
      child: field,
    );
  }

  /// The field. Hovering shows in full what it searches, since a hint longer
  /// than a narrow field («Пошук: Код, назва, Повне найменування, Код ЄДРПОУ…»)
  /// is cut inside it.
  Widget _field(BuildContext context, FocusNode? list) =>
      switch (tooltip ?? hint) {
        final h? when h.isNotEmpty => Tooltip(
          message: h,
          excludeFromSemantics: true,
          child: _input(context, list),
        ),
        _ => _input(context, list),
      };

  Widget _input(BuildContext context, FocusNode? list) => TextField(
    controller: controller,
    focusNode: focusNode,
    autofocus: autofocus,
    selectAllOnFocus: selectAllOnFocus,
    // A phone keyboard shows «Пошук» on its Enter key.
    textInputAction: TextInputAction.search,
    onChanged: onChanged,
    onSubmitted: list == null
        ? onSubmitted
        : (text) {
            onSubmitted?.call(text);
            list.requestFocus();
          },
    decoration: DsFieldStyle.labelled(
      context,
      label,
      InputDecoration(
        // The dense theme makes the box DsSize.control high; a tall field gets
        // padding that brings its line up to finger height.
        contentPadding: tall
            ? DsFieldStyle.contentPadding.copyWith(
                top: (DsSize.touchTarget - DsLineHeight.body) / 2,
                bottom: (DsSize.touchTarget - DsLineHeight.body) / 2,
              )
            : null,
        hintText: hint,
        prefixIcon: const Icon(DsIcons.search, size: DsSize.fieldIcon),
        // The glyph stands where a field to write in has its mark.
        border: DsFieldStyle.borderOf(
          Theme.of(context).colorScheme,
          DsColors.of(context),
          DsShape.of(context),
          writes: false,
        ),
        suffixIcon: onClear == null
            ? null
            : _ClearButton(controller: controller, onClear: onClear),
      ),
      writes: false,
      top: tall ? (DsSize.touchTarget - DsLineHeight.body) / 2 : null,
    ),
  );
}

/// «Очистити» of the field, there while the field has something to clear; its
/// place stays, so the text of the field does not move.
class _ClearButton extends StatelessWidget {
  const _ClearButton({required this.controller, required this.onClear});

  final TextEditingController? controller;
  final VoidCallback? onClear;

  @override
  Widget build(BuildContext context) {
    final button = DsFieldButton(
      id: 'search-clear',
      icon: DsIcons.close,
      tooltip: 'Очистити',
      onPressed: onClear,
    );
    final text = controller;
    if (text == null) return button;
    return ValueListenableBuilder(
      valueListenable: text,
      builder: (context, value, _) => value.text.isEmpty
          ? const SizedBox(width: DsSize.fieldButton)
          : button,
    );
  }
}

/// Ctrl+F anywhere in [child] moves the keyboard to the screen's search field
/// ([search] is the focus of its [DsSearchField]) and selects its text, so the
/// next letters replace the query («Поле пошуку над списком»). Letters typed
/// right after the shortcut are not lost, however fast they come
/// ([TypedIntoField]). A screen wraps its list and search field in it; the
/// browser's own search does not work over the Flutter canvas anyway.
class DsFindScope extends StatelessWidget {
  const DsFindScope({
    super.key,
    required this.search,
    required this.controller,
    required this.child,
  });

  /// The search shortcut.
  static const findKey = PrimaryActivator(LogicalKeyboardKey.keyF);

  final FocusNode search;

  /// The search text, selected in full when the shortcut is pressed.
  final TextEditingController controller;
  final Widget child;

  void _find() {
    TypedIntoField.begin(search);
    search.requestFocus();
    controller.selection = TextSelection(
      baseOffset: 0,
      extentOffset: controller.text.length,
    );
  }

  @override
  Widget build(BuildContext context) =>
      CallbackShortcuts(bindings: {findKey: _find}, child: child);
}
