import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../format/plural.dart';
import '../../validation/error_stops.dart';
import '../../validation/validation_errors.dart';
import '../actions/app_commands.dart';
import '../ds/ds.dart';
import '../error_view/error_view.dart';

/// The error banner for the last save of a form, a document or a catalog card
/// («Банер»):
///
/// * the error text, and under it the messages the form has no place for
///   ([unshown]: the whole document, a field it does not show); field messages
///   appear under their fields and in the cells;
/// * with field messages, the counter «3 помилки» and, when there is more than
///   one place to go ([ErrorStops.length]), «Наступна помилка» ([onNext]; F8 is
///   [nextKey], and Shift+F8, [previousKey], goes back);
/// * after these, the [actions] of the place, supplied by the form (what the
///   modules put beside the rejection, `PlaceActions`);
/// * it takes the keyboard ([focusNode]) when the error belongs to no field and
///   the form leads there ([BannerStop]); a screen reader then reads its text
///   (a live region), and a ring shows where the keyboard is;
/// * each new [pulse] flashes it ([DsAttentionFlash]), so a second «Провести»
///   with the same error shows that it was rejected again.
///
/// Without field messages it is the plain error banner, with its details
/// ([errorDetailsOf]).
class FormErrorNote extends StatefulWidget {
  const FormErrorNote({
    super.key,
    required this.error,
    this.errors = ValidationErrors.none,
    this.unshown = const [],
    this.stops,
    this.onNext,
    this.onClose,
    this.focusNode,
    this.pulse = 0,
    this.actions,
  });

  final Object error;

  /// The field messages of [error], read by the form.
  final ValidationErrors errors;

  /// The messages of [errors] no field or cell shows: the lines of the
  /// banner.
  final List<ValidationError> unshown;

  /// Where the errors are; with `null` the banner has no «Наступна».
  final ErrorStops? stops;

  final VoidCallback? onNext;
  final VoidCallback? onClose;
  final FocusNode? focusNode;

  /// The number of flashes requested ([DsAttentionFlash.pulse]).
  final int pulse;

  /// Extra buttons after «Наступна помилка»: those the modules put beside the
  /// rejection (`PlaceActions` of the form); `null` if there are none.
  final Widget? actions;

  /// «Наступна помилка» from anywhere in the form (an IDE's key: F8).
  static const nextKey = SingleActivator(LogicalKeyboardKey.f8);

  /// «Попередня помилка».
  static const previousKey = SingleActivator(
    LogicalKeyboardKey.f8,
    shift: true,
  );

  /// The banner itself (`status:form-errors`), the counter and the button.
  static const bannerKey = Key('form-errors');
  static const counterKey = Key('form-errors-count');
  static const nextButtonKey = Key('form-errors-next');

  /// «3 помилки».
  static String countText(int n) => counted(n, 'помилка', 'помилки', 'помилок');

  @override
  State<FormErrorNote> createState() => _FormErrorNoteState();
}

class _FormErrorNoteState extends State<FormErrorNote> {
  bool _focused = false;

  @override
  Widget build(BuildContext context) {
    final error = widget.error;
    final errors = widget.errors;
    final text = describeError(error);
    final stops = widget.stops;
    final next = widget.onNext;
    final count = errors.distinctCount;
    final details = errors.isEmpty
        ? errorDetailsOf(error)
        : distinctDetails(text, [for (final m in widget.unshown) m.message]);
    final banner = NoticeBanner(
      key: FormErrorNote.bannerKey,
      tone: StatusTone.error,
      strip: true,
      text: text,
      details: details,
      actions: [
        if (count > 0)
          StatusPill(
            key: FormErrorNote.counterKey,
            tone: StatusTone.error,
            label: FormErrorNote.countText(count),
          ),
        if (next != null && stops != null && stops.length > 1)
          // The hint belongs to the button: a tooltip outside a button would
          // give its text to the surrounding node, here the banner itself.
          Semantics(
            container: true,
            child: Tooltip(
              message: AppCommands.byInput(
                context,
                keys:
                    'Перейти до наступного місця з помилкою; Shift+F8 — '
                    'до попереднього',
                touch: 'Перейти до наступного місця з помилкою',
              ),
              child: TextButton.icon(
                key: FormErrorNote.nextButtonKey,
                onPressed: next,
                icon: const Icon(DsIcons.arrowDown),
                // The key in the label, as the buttons of the title bar.
                label: KeyLabel(
                  AppCommands.withKey(
                    context,
                    'Наступна помилка',
                    FormErrorNote.nextKey,
                  ),
                ),
              ),
            ),
          ),
        ?widget.actions,
      ],
      onClose: widget.onClose,
    );
    // A single separate node for screen readers, whose label holds the text,
    // the lines and the counter. It is announced when it appears or changes (a
    // live region speaks only its own label, not the nodes under it) and read
    // when it takes the focus (the focus of [Focus] is this node's).
    return Semantics(
      container: true,
      liveRegion: true,
      label: [
        text,
        ...details,
        if (count > 0) FormErrorNote.countText(count),
      ].join('\n'),
      child: Focus(
        focusNode: widget.focusNode,
        canRequestFocus: widget.focusNode != null,
        skipTraversal: true,
        onFocusChange: (f) => setState(() => _focused = f),
        child: DsAttentionFlash(
          pulse: widget.pulse,
          child: DecoratedBox(
            position: DecorationPosition.foreground,
            decoration: BoxDecoration(
              // The theme's focus border, like the one on the current cell of a
              // grid.
              border: _focused
                  ? Border.all(
                      color: DsColors.of(context).focusRing,
                      width: DsGrid.cursorWidth,
                    )
                  : null,
            ),
            child: banner,
          ),
        ),
      ),
    );
  }
}
