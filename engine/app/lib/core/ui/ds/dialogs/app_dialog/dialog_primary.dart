part of 'app_dialog.dart';

/// The main action of an [AppDialog]: the last button of its action row and,
/// unless it is dangerous, its Ctrl+Enter (Ctrl+Enter confirms every dialog but
/// a dangerous one).
///
/// The set is closed, so the compiler enforces the rule: a dialog cannot show a
/// main button whose action its Ctrl+Enter does not know. With a main button of
/// any widget type and Ctrl+Enter as a separate `onSubmit`, the caller can
/// easily forget the latter.
///
/// * [DialogPrimary.button]: a `FilledButton` (with a spinner in place of its
///   icon while [busy]); Ctrl+Enter anywhere in the dialog, including a text
///   field, presses it. While it is disabled, the key says `disabledReason`, as
///   the key of an unavailable action does.
/// * [DialogPrimary.dangerous]: a `DangerButton` (deletes, resets, reopens a
///   period, lifts a protection). It is never the default and never pressed by
///   a key; the user reaches it with Tab or →. With `typedConfirmation: true`
///   the dialog asks the user to type the name of what will be destroyed
///   (deleting or resetting a database): the typed name is the safeguard, so
///   Ctrl+Enter presses the button once the name matches.
/// * [DialogPrimary.hostActions]: the buttons of the `ActionHost` around the
///   dialog (`ActionButtons`); the key of its main action belongs to the host
///   (`AppCommands.submit`).
sealed class DialogPrimary {
  const DialogPrimary({this.order});

  /// The main button of the dialog: Ctrl+Enter = [onPressed].
  const factory DialogPrimary.button({
    Key? key,
    required Widget label,
    required VoidCallback? onPressed,
    IconData? icon,
    bool busy,
    bool autofocus,
    FocusNode? focusNode,
    String? disabledReason,
    double? order,
  }) = _ButtonPrimary;

  /// A destructive confirmation: a `DangerButton`, not confirmed by a key.
  const factory DialogPrimary.dangerous({
    Key? key,
    required Widget label,
    required VoidCallback? onPressed,
    IconData? icon,
    bool autofocus,
    FocusNode? focusNode,
    bool typedConfirmation,
    double? order,
  }) = _DangerousPrimary;

  /// The buttons of the `ActionHost` around the dialog (`ActionButtons`):
  /// Ctrl+Enter is the key of the host's main action.
  const factory DialogPrimary.hostActions({required Widget buttons}) =
      _HostPrimary;

  /// The position of the button in the dialog's Tab order
  /// (`NumericFocusOrder`); if `null`, tree order.
  final double? order;

  /// Marks the button's place in its dialog: a test harness finds the main
  /// button under it (the dialog builds the button from this declaration).
  static const slotKey = ValueKey('dialog-primary');

  /// Whether the key never presses it.
  bool get dangerous => false;

  Widget _button();

  /// What Ctrl+Enter does in the dialog of [context]; `null` if the key does
  /// not belong to the dialog (a dangerous action, the host's actions). Used by
  /// the containers of the design system ([AppDialog], `AppCard`), which bind
  /// it around themselves.
  VoidCallback? submitIn(BuildContext context) => null;

  /// The button, for the containers of the design system ([AppDialog],
  /// `AppCard`): under [slotKey], in its [order].
  Widget build() {
    final button = KeyedSubtree(key: slotKey, child: keyedAction(_button()));
    final order = this.order;
    return order == null
        ? button
        : FocusTraversalOrder(order: NumericFocusOrder(order), child: button);
  }
}

final class _ButtonPrimary extends DialogPrimary {
  const _ButtonPrimary({
    this.key,
    required this.label,
    required this.onPressed,
    this.icon,
    this.busy = false,
    this.autofocus = false,
    this.focusNode,
    this.disabledReason,
    super.order,
  });

  final Key? key;
  final Widget label;
  final VoidCallback? onPressed;
  final IconData? icon;
  final bool busy;
  final bool autofocus;
  final FocusNode? focusNode;
  final String? disabledReason;

  @override
  Widget _button() {
    final pressed = busy ? null : onPressed;
    if (icon case final icon?) {
      return BusyButton(
        key: key,
        busy: busy,
        onPressed: onPressed,
        icon: icon,
        label: label,
        autofocus: autofocus,
        focusNode: focusNode,
      );
    }
    return FilledButton(
      key: key,
      autofocus: autofocus,
      focusNode: focusNode,
      onPressed: pressed,
      child: busy
          ? Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                const DsSpinner(),
                const SizedBox(width: DsSpace.sm),
                label,
              ],
            )
          : label,
    );
  }

  @override
  VoidCallback? submitIn(BuildContext context) => () {
    // A held key does not press it twice; a busy dialog is pressed once.
    if (busy) return;
    if (onPressed case final press?) {
      press();
      return;
    }
    final reason = disabledReason;
    if (reason != null && reason.isNotEmpty) {
      showSnack(context, reason, tone: StatusTone.warning, replace: true);
    }
  };
}

final class _DangerousPrimary extends DialogPrimary {
  const _DangerousPrimary({
    this.key,
    required this.label,
    required this.onPressed,
    this.icon,
    this.autofocus = false,
    this.focusNode,
    this.typedConfirmation = false,
    super.order,
  });

  final Key? key;
  final Widget label;
  final VoidCallback? onPressed;
  final IconData? icon;
  final bool autofocus;
  final FocusNode? focusNode;

  /// The user types the name of what will be destroyed to enable the button;
  /// then Ctrl+Enter presses it (and does nothing until the name matches).
  final bool typedConfirmation;

  @override
  bool get dangerous => !typedConfirmation;

  @override
  VoidCallback? submitIn(BuildContext context) =>
      typedConfirmation ? () => onPressed?.call() : null;

  @override
  Widget _button() => DangerButton(
    key: key,
    onPressed: onPressed,
    label: label,
    icon: icon,
    autofocus: autofocus,
    focusNode: focusNode,
  );
}

final class _HostPrimary extends DialogPrimary {
  const _HostPrimary({required this.buttons});

  final Widget buttons;

  @override
  Widget _button() => buttons;
}
