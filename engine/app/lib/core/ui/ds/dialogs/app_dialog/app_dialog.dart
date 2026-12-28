/// Design system dialogs («Діалоги»): the [AppDialog] scaffold. The standard
/// flows built on it are in the folders next to this one: `confirm_dialog/`
/// (`showConfirmDialog`), `unsaved_changes_dialog/`, `drill_menu_dialog/`,
/// `month_picker_dialog/`.
///
/// Every dialog still opens through `showAppDialog`
/// (`core/ui/app_dialog/app_dialog.dart`); the design system decides only how a
/// dialog looks: its size, header, padding and the order of its buttons.
///
/// Like the buttons (`buttons/button_style.dart`), the components pass their
/// `key` to the Material widget they build (the [Dialog], the button), so a
/// test finds that widget by its `Key('…')`; the constructors take `key`
/// without passing it to `super`.
library;

// ignore_for_file: use_key_in_widget_constructors, prefer_initializing_formals

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../actions/app_commands.dart';
import '../../../app_dialog/app_dialog.dart' show DialogHost, FillsWindow;
import '../../../dialog_size.dart';
import '../../buttons/busy_button/busy_button.dart';
import '../../buttons/danger_button/danger_button.dart';
import '../../buttons/toolbar_icon_button/toolbar_icon_button.dart';
import '../../feedback/snack/snack.dart';
import '../../icons/ds_icons.dart';
import '../../page/page_style.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../../tokens/ds_tone.dart';
import '../arrow_focus/arrow_focus.dart';
import '../dialog_style.dart';
import '../dialog_transition/dialog_transition.dart';

export '../../../dialog_size.dart' show DialogSize;

part 'dialog_primary.dart';

/// The button that declines or closes a dialog. It is always first in the
/// action row and always a `TextButton` («Порядок кнопок у діалозі»).
enum DialogDismiss {
  /// «Скасувати»: the dialog asks something; declining changes nothing.
  cancel('Скасувати'),

  /// «Закрити»: an informational dialog, a viewer, a result.
  close('Закрити'),

  /// «Пізніше»: an offer the user may take up later (from an edition module);
  /// declining changes nothing.
  later('Пізніше'),

  /// «Ні, дякую»: an offer from an edition module that the user turns down;
  /// declining changes nothing.
  noThanks('Ні, дякую'),

  /// No dismiss button (a drill menu, a dialog whose content closes it).
  /// Esc still closes the dialog.
  none('');

  const DialogDismiss(this.label);

  final String label;
}

/// The scaffold of every dialog: a standard [size], the header with the [title]
/// (role `DsText.title`, strong), the padded body and the action row.
///
/// **Buttons.** The row is built in the single order of the system:
/// 1. the [dismiss] button («Скасувати» / «Закрити», `TextButton`), which pops
///    [dismissResult];
/// 2. the secondary [actions], in the given order;
/// 3. the [primary] action, a `FilledButton` (or a `DangerButton` for a
///    destructive one), last, at the right edge.
///
/// [footer] sits at the left of the same row (a hint about the keys, a status
/// line).
///
/// **Keyboard**. Esc closes the dialog with `null` (the dialog route does it; a
/// confirmation reads `null` as «no»). Enter presses the focused button: the
/// caller gives the [primary] button `autofocus: true` when the dialog has no
/// field, and in a dialog without a primary action the dismiss button gets the
/// focus itself ([dismissAutofocus]). Ctrl+Enter anywhere in the dialog,
/// including a text field where Enter moves to the next field, runs the
/// [primary] action unless it is dangerous ([DialogPrimary]: the compiler
/// enforces this). [onSubmit] is what Ctrl+Enter runs in a dialog without a
/// main button in its row (a frame, a dialog whose content holds its commands).
///
/// **Body.** A [DialogSize.small] / [DialogSize.medium] dialog is as high as
/// [child] ([fitContent]), and the body scrolls when it does not fit
/// ([scrollable]). A [DialogSize.large] / [DialogSize.full] dialog has its own
/// height, which [child] fills (a list or a table uses `Expanded` inside); pass
/// `fitContent: true` to let such a dialog shrink to its content instead (the
/// report of a run). `scrollable: false` gives [child] a bounded height instead
/// of a scroll view (for a child with its own `ListView`). [padded] `false`
/// lets a table or a menu reach the dialog's edges.
///
/// **On a phone** (`DsDialog.fillsScreen`: narrower than `DsBreakpoint.phone`
/// or as low as a phone held landscape) the dialog is a page over the whole
/// window: a top bar with «Назад» (the [dismiss] button: its label is the
/// tooltip, and it keeps its key and `action:dismiss`) and the title, then the
/// body, and at the bottom the [headerActions], [actions] and [primary] with
/// the [footer] above them. An [alert] (a short question) stays a window in the
/// middle, as Material 3 alerts do. Nothing changes on a tablet or desktop. The
/// state of [child] (typed text, the focus, what is unfolded) survives a switch
/// between the two layouts (the phone is rotated, the window resized).
///
/// [AppDialog.frame] is the bare sized frame for content that brings its own
/// header and buttons (the catalog card, the command palette); [top] anchors it
/// below the top edge of the window. On a phone it fills the window too.
///
/// The dialog's key is on the Material [Dialog] it builds, so tests can find it
/// with `find.byType(Dialog)` and `find.byKey(...)`.
class AppDialog extends StatefulWidget {
  const AppDialog({
    Key? key,
    required this.title,
    required this.child,
    this.size = DialogSize.medium,
    this.dismiss = DialogDismiss.cancel,
    this.dismissLabel,
    this.dismissKey,
    this.dismissResult,
    this.onDismiss,
    this.dismissAutofocus,
    this.dismissEnabled = true,
    this.actions = const [],
    this.primary,
    this.footer,
    this.headerActions = const [],
    this.closeButton = false,
    this.icon,
    this.iconTone = StatusTone.info,
    this.onSubmit,
    this.fitContent,
    this.scrollable,
    this.padded = true,
    this.dividers,
    this.semanticsId,
    this.alert,
  }) : assert(
         primary == null || onSubmit == null,
         'the submit key of a dialog with a main button is that button',
       ),
       _key = key,
       top = false,
       _frame = false;

  /// A sized dialog without header, padding and action row: the [child]
  /// draws them itself.
  const AppDialog.frame({
    Key? key,
    required this.child,
    this.size = DialogSize.large,
    this.onSubmit,
    this.fitContent,
    this.top = false,
    this.semanticsId,
  }) : _key = key,
       title = null,
       dismiss = DialogDismiss.none,
       dismissLabel = null,
       dismissKey = null,
       dismissResult = null,
       onDismiss = null,
       dismissAutofocus = false,
       dismissEnabled = true,
       actions = const [],
       primary = null,
       footer = null,
       headerActions = const [],
       closeButton = false,
       icon = null,
       iconTone = StatusTone.info,
       scrollable = false,
       padded = false,
       dividers = false,
       alert = false,
       _frame = true;

  /// The title; a [String] or a widget (the year switcher of the month
  /// picker).
  final Object? title;
  final Widget child;
  final DialogSize size;
  final Key? _key;
  final DialogDismiss dismiss;

  /// Another name of the refusal («Ні», «Лишити як є»): still the first
  /// button, still a `TextButton`.
  final String? dismissLabel;
  final Key? dismissKey;

  /// What the dismiss button and the close icon pop.
  final Object? dismissResult;

  /// Replaces popping [dismissResult] (a dialog that must finish something
  /// first).
  final VoidCallback? onDismiss;

  /// Whether the dismiss button takes the focus; by default it does when there
  /// is no [primary] action (an informational dialog that Enter closes).
  final bool? dismissAutofocus;

  /// `false` while the dialog saves: the dismiss button and the close
  /// icon are inactive.
  final bool dismissEnabled;

  /// Secondary actions, between the dismiss button and [primary].
  final List<Widget> actions;

  /// The main action: last, at the right edge, and the dialog's Ctrl+Enter
  /// unless it is dangerous ([DialogPrimary]).
  final DialogPrimary? primary;

  /// Left part of the action row.
  final Widget? footer;

  /// Commands in the header, before the close icon («Копіювати», «Зберегти»);
  /// on a phone they are at the bottom, before [actions].
  final List<Widget> headerActions;

  /// The close icon in the header («Закрити (Esc)»), for large dialogs whose
  /// action row is far away or absent. On a phone «Назад» is there instead.
  final bool closeButton;

  /// A pictogram before the title: a warning before a dangerous action
  /// ([iconTone] `StatusTone.error`), information.
  final IconData? icon;
  final StatusTone iconTone;

  /// Ctrl+Enter anywhere in the dialog, for a dialog without a [primary]
  /// action (with one, the key is its action).
  final VoidCallback? onSubmit;

  /// Whether the dialog is as high as its content (up to the height of [size]);
  /// if `null`, it is for [DialogSize.small] and [DialogSize.medium].
  final bool? fitContent;

  /// Whether the body is a scroll view; if `null`, it is when [fitContent].
  final bool? scrollable;
  final bool padded;

  /// [AppDialog.frame] under the top edge of the window (the command
  /// palette, Ctrl+K), not in its middle.
  final bool top;

  /// Lines under the header and above the action row; if `null`, a dialog with
  /// its own height has them.
  final bool? dividers;

  /// `dialog:<semanticsId>` in the semantics tree. If `null`, the text key of
  /// the dialog is used (`Key('close-month-dialog')` →
  /// `dialog:close-month-dialog`), and without one there is no identifier. The
  /// dismiss button is always `action:dismiss`; a [primary] or [actions] button
  /// built in place with a text key is `action:<key>`.
  final String? semanticsId;

  /// A short question (a confirmation, a choice from a few entries, the month):
  /// on a phone it stays a window in the middle instead of filling the screen
  /// (Material 3 alerts). If `null`, a [DialogSize.small] dialog is one.
  final bool? alert;

  final bool _frame;

  @override
  State<AppDialog> createState() => _AppDialogState();
}

class _AppDialogState extends State<AppDialog> {
  /// The body keeps its state when the dialog switches between a window
  /// and a page (a phone turned, a window resized across the breakpoint).
  final _body = GlobalKey(debugLabel: 'AppDialog body');

  AppDialog get w => widget;

  /// The identifier of the dialog: [AppDialog.semanticsId] (a full
  /// `dialog:…` is taken as it is), else its text key.
  String? get _dialogId => switch (w.semanticsId ?? keyName(w._key)) {
    null || '' => null,
    final id when id.startsWith('dialog:') => id,
    final id => 'dialog:$id',
  };

  void _dismiss(BuildContext context) {
    if (w.onDismiss != null) {
      w.onDismiss!();
    } else {
      Navigator.of(context).pop(w.dismissResult);
    }
  }

  bool get _fits => w.fitContent ?? !w.size.fixedHeight;

  @override
  Widget build(BuildContext context) {
    final full = w.size == DialogSize.full;
    final phone = DsDialog.fillsScreen(MediaQuery.sizeOf(context));
    final alert = w.alert ?? w.size == DialogSize.small;
    // On a phone every dialog but a short question is a page.
    final page = phone && (full || !alert);
    final child = KeyedSubtree(key: _body, child: w.child);
    // A dialog under another dialog is veiled: one scrim for the stack.
    final Widget body = DsDialog.covered(
      context,
      child: w._frame
          ? child
          // Arrows move the focus between the dialog's buttons and entries (a
          // menu, a list, the months); the web maps them to scrolling by
          // default. A text field keeps them for its caret ([ArrowFocus]), and
          // grids inside keep their own, whose keys are nearer to the focus.
          : ArrowFocus(
              child: page ? _page(context, child) : _scaffold(context, child),
            ),
    );
    if (full || page) {
      final dialog = Dialog.fullscreen(key: w._key, child: body);
      // A phone page and a full-size window keep their header out of the strip
      // of buttons that the shell keeps over the dialogs ([_page],
      // [_scaffold]). A frame with its own header (the print preview) starts
      // below the top bar instead, on a phone and a desktop alike, so those
      // buttons cover none of its fields and buttons (the report button would
      // otherwise sit over «Друкувати» of the preview).
      return _withSubmit(
        page || w._frame
            ? DsDialog.belowTopEnd(dialog, always: w._frame)
            : dialog,
        page: page,
        // A frame starts under the top bar: the bar shows dimmed above it.
        fills: !w._frame,
      );
    }
    final box = dialogSize(context, w.size);
    final dialog = Dialog(
      key: w._key,
      alignment: w.top ? Alignment.topCenter : null,
      insetPadding: w.top
          ? const EdgeInsets.fromLTRB(
              DialogSize.inset,
              DsDialog.topOffset,
              DialogSize.inset,
              DialogSize.inset,
            )
          : const EdgeInsets.all(DialogSize.inset),
      clipBehavior: Clip.antiAlias,
      child: !_fits
          ? SizedBox(width: box.width, height: box.height, child: body)
          : ConstrainedBox(
              constraints: BoxConstraints(
                minWidth: box.width,
                maxWidth: box.width,
                maxHeight: box.height,
              ),
              child: body,
            ),
    );
    return _withSubmit(dialog, page: false, fills: false);
  }

  /// [dialog] moving in and out with its route ([DialogTransition]: a
  /// page of a phone slides up, a window grows in), with its identifier
  /// and its Ctrl+Enter.
  Widget _withSubmit(Widget dialog, {required bool page, required bool fills}) {
    dialog = FillsWindow(
      fills: fills,
      child: DialogTransition(
        kind: page ? DialogMotionKind.sheet : DialogMotionKind.pop,
        child: dialog,
      ),
    );
    final id = _dialogId;
    if (id != null) {
      dialog = Semantics(
        identifier: id,
        container: true,
        explicitChildNodes: true,
        child: dialog,
      );
    }
    final submit = w.primary?.submitIn(context) ?? w.onSubmit;
    if (submit == null) return dialog;
    return CallbackShortcuts(
      bindings: {
        const PrimaryActivator(LogicalKeyboardKey.enter): submit,
        const PrimaryActivator(LogicalKeyboardKey.numpadEnter): submit,
      },
      child: dialog,
    );
  }

  /// The title in the header; a widget title is used as it is.
  Widget _title(BuildContext context, {int? maxLines}) {
    final title = w.title;
    return DefaultTextStyle.merge(
      style: DsText.title(context).strong,
      maxLines: maxLines,
      overflow: maxLines == null ? null : TextOverflow.ellipsis,
      // The title is the heading of the dialog for a screen reader and for
      // a script that walks the semantics tree.
      child: Semantics(
        header: true,
        child: title is Widget ? title : Text(title?.toString() ?? ''),
      ),
    );
  }

  Widget? _iconOf(BuildContext context) => switch (w.icon) {
    final icon? => Icon(
      icon,
      size: DsSize.iconLg,
      color: Theme.of(context).colorScheme.toneColor(w.iconTone),
    ),
    null => null,
  };

  /// The body of [child] between the header and the action row: padded, in
  /// a scroll view when [scrolls].
  Widget _content(
    Widget child, {
    required bool scrolls,
    required bool lines,
    double side = DsDialog.padding,
  }) {
    final pad = w.padded ? side : 0.0;
    Widget content = Padding(
      padding: EdgeInsets.symmetric(horizontal: pad),
      child: child,
    );
    // Between the lines the body keeps a gap above and below.
    final gap = EdgeInsets.symmetric(vertical: lines ? DsDialog.gap : 0);
    if (scrolls) {
      // A scrolling viewport clips anything above its top edge, such as the
      // thick outline of a first field with the keyboard. So the scroll view
      // keeps the gap under the title inside its own top, always at least
      // [DsForm.labelRoom] («Діалоги»).
      content = SingleChildScrollView(
        padding: gap.copyWith(top: DsDialog.gap),
        child: content,
      );
    } else if (lines) {
      content = Padding(padding: gap, child: content);
    }
    return content;
  }

  Widget _scaffold(BuildContext context, Widget child) {
    final fills = !_fits;
    final scrolls = w.scrollable ?? _fits;
    final lines = w.dividers ?? w.size.fixedHeight;
    final icon = _iconOf(context);
    // A full-size window fills the window, so its title and buttons stay out of
    // the strip of buttons that the shell keeps over the dialogs.
    final end = w.closeButton ? DsDialog.headerCloseRight : DsDialog.padding;
    final full = w.size == DialogSize.full;
    // A full-size window in a low one gives its height to the content.
    final low = full && DsBreakpoint.isLowWindow(MediaQuery.sizeOf(context));
    final Widget header = ValueListenableBuilder<double>(
      valueListenable: DialogHost.topEndRoom,
      builder: (context, room, row) => Padding(
        padding: EdgeInsetsDirectional.fromSTEB(
          DsDialog.padding,
          low ? DsSpace.lg : DsDialog.headerTop,
          full ? math.max(end, room) : end,
          // A scrolling body keeps the gap under the title inside its viewport
          // (below), so the spacing looks the same.
          lines
              ? DsDialog.headerBottom
              : scrolls
              ? 0
              : DsDialog.gap,
        ),
        child: row,
      ),
      child: Row(
        children: [
          if (icon != null) ...[icon, const SizedBox(width: DsSpace.lg)],
          Expanded(child: _title(context)),
          for (final a in w.headerActions) ...[
            const SizedBox(width: DsDialog.actionGap),
            keyedAction(a),
          ],
          if (w.closeButton) ...[
            const SizedBox(width: DsDialog.actionGap),
            ToolbarIconButton(
              key: const Key('dialog-close'),
              icon: DsIcons.close,
              tooltip: AppCommands.withKey(
                context,
                'Закрити',
                DsDialog.closeKey,
              ),
              onPressed: w.dismissEnabled ? () => _dismiss(context) : null,
            ),
          ],
        ],
      ),
    );
    final content = _content(child, scrolls: scrolls, lines: lines);
    final row = _actionRow(context);
    return Column(
      mainAxisSize: fills ? MainAxisSize.max : MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        header,
        if (lines) const Divider(height: 1),
        if (fills) Expanded(child: content) else Flexible(child: content),
        if (lines && row != null) const Divider(height: 1),
        if (row != null)
          Padding(
            padding: EdgeInsets.fromLTRB(
              DsDialog.padding,
              low ? DsSpace.lg : DsDialog.actionsTop,
              DsDialog.padding,
              low ? DsSpace.lg : DsDialog.actionsBottom,
            ),
            child: row,
          )
        else
          const SizedBox(height: DsDialog.actionsBottom),
      ],
    );
  }

  /// The dismiss button of the action row: `action:dismiss`.
  Widget _dismissButton(BuildContext context) => withSemanticsId(
    'action:dismiss',
    TextButton(
      key: w.dismissKey,
      autofocus: w.dismissAutofocus ?? w.primary == null,
      onPressed: w.dismissEnabled ? () => _dismiss(context) : null,
      child: Text(w.dismissLabel ?? w.dismiss.label),
    ),
  );

  /// The buttons at the end of a row, in their order.
  Widget _end(List<Widget> buttons) => Wrap(
    alignment: WrapAlignment.end,
    crossAxisAlignment: WrapCrossAlignment.center,
    spacing: DsDialog.actionGap,
    runSpacing: DsSpace.xs,
    children: buttons,
  );

  Widget? _actionRow(BuildContext context) {
    final buttons = [
      if (w.dismiss != DialogDismiss.none) _dismissButton(context),
      // A Material button built in place is `action:<its key>`; a design system
      // button sets its identifier itself (its key is on the Material button it
      // builds).
      for (final a in w.actions) keyedAction(a),
      if (w.primary case final p?) p.build(),
    ];
    final footer = w.footer;
    if (buttons.isEmpty && footer == null) return null;
    final end = _end(buttons);
    if (footer == null) {
      return Align(alignment: AlignmentDirectional.centerEnd, child: end);
    }
    return Row(
      children: [
        Expanded(child: footer),
        const SizedBox(width: DsDialog.actionGap),
        end,
      ],
    );
  }

  /// The dialog as a page of a phone: «Назад» and the title on top, the
  /// body over the rest of the window, the commands at the bottom.
  Widget _page(BuildContext context, Widget child) {
    final scrolls = w.scrollable ?? _fits;
    final icon = _iconOf(context);
    // «Назад» is the dismiss button, with its label, key and identifier; in a
    // dialog without one it goes back as Esc does.
    final label = w.dismiss == DialogDismiss.none
        ? DsDialog.backLabel
        : (w.dismissLabel ?? w.dismiss.label);
    final back = withSemanticsId(
      'action:dismiss',
      IconButton(
        key: w.dismiss == DialogDismiss.none
            ? DsDialog.backKey
            : (w.dismissKey ?? DsDialog.backKey),
        tooltip: label,
        icon: const Icon(DsIcons.arrowLeft),
        onPressed: !w.dismissEnabled
            ? null
            : w.dismiss == DialogDismiss.none
            ? () => unawaited(Navigator.of(context).maybePop())
            : () => _dismiss(context),
      ),
    );
    // The shell keeps its buttons over the dialogs at the top end of the
    // window, so the title stays out of their strip.
    final header = SizedBox(
      height: DsPage.titleBarHeight,
      child: ValueListenableBuilder<double>(
        valueListenable: DialogHost.topEndRoom,
        builder: (context, room, row) => Padding(
          padding: EdgeInsetsDirectional.only(
            start: DsSpace.xs,
            end: math.max(DsPage.gutter, room),
          ),
          child: row,
        ),
        child: Row(
          children: [
            back,
            const SizedBox(width: DsSpace.xs),
            if (icon != null) ...[icon, const SizedBox(width: DsSpace.md)],
            Expanded(child: _title(context, maxLines: 2)),
          ],
        ),
      ),
    );
    final buttons = [
      for (final a in w.headerActions) keyedAction(a),
      for (final a in w.actions) keyedAction(a),
      if (w.primary case final p?) p.build(),
    ];
    final footer = w.footer;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        header,
        const Divider(height: 1),
        Expanded(
          child: _content(
            child,
            scrolls: scrolls,
            lines: true,
            side: DsPage.gutter,
          ),
        ),
        if (buttons.isNotEmpty || footer != null) ...[
          const Divider(height: 1),
          Padding(
            padding: const EdgeInsets.fromLTRB(
              DsPage.gutter,
              DsSpace.md,
              DsPage.gutter,
              DsSpace.md,
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: [
                ?footer,
                if (footer != null && buttons.isNotEmpty)
                  const SizedBox(height: DsSpace.sm),
                if (buttons.isNotEmpty)
                  Align(
                    alignment: AlignmentDirectional.centerEnd,
                    child: _end(buttons),
                  ),
              ],
            ),
          ),
        ],
      ],
    );
  }
}
