import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart' show FillsWindow;
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `AppDialog`: the title, the dismiss button, the actions and the primary
/// one, Esc and Ctrl+Enter.
class AppDialogHarness extends Harness {
  AppDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AppDialogHarness>(
    'діалог',
    _isDialog,
    AppDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// The `AppDialog`: the root, inside it (a standard dialog) or around it
  /// (a key on the Material `Dialog`).
  Element get _dialogElement {
    final e = element;
    if (e.widget is AppDialog) return e;
    for (final d in descendantsOf(e)) {
      if (d.widget is AppDialog) return d;
    }
    Element? around;
    e.visitAncestorElements((a) {
      if (a.widget is AppDialog) {
        around = a;
        return false;
      }
      return true;
    });
    if (around != null) return around!;
    throw HarnessFailure('$description: це не AppDialog.');
  }

  AppDialog get _dialog => _dialogElement.widget as AppDialog;

  /// A finder of the current instance of a widget of the dialog (the
  /// primary button of this very build).
  Finder _current(Widget? Function(AppDialog d) pick, String what) =>
      ComputedFinder(() {
        if (!exists) return const [];
        final w = pick(_dialog);
        if (w == null) return const [];
        return find.byWidget(w).evaluate();
      }, what);

  /// The title (also of a widget title: its text).
  String get title {
    final t = _dialog.title;
    if (t is String) return t;
    if (t is Widget) {
      final found = find.byWidget(t).evaluate();
      return found.isEmpty ? '' : textsUnder(found.first).join(' ');
    }
    return '';
  }

  /// The Material `Dialog` (its key is the dialog's key).
  Key? get key {
    for (final d in descendantsOf(_dialogElement)) {
      if (d.widget is Dialog) return d.widget.key;
    }
    return null;
  }

  /// The frame of the dialog as painted (its `Material`).
  Rect get frameRect {
    for (final d in descendantsOf(_dialogElement)) {
      if (d.widget is Material) {
        return tester.getRect(elementFinder(d, 'рамка діалогу'));
      }
    }
    throw HarnessFailure('$description: немає рамки.');
  }

  /// Whether it counts as a dialog that hides the whole window under an opaque
  /// page (`FillsWindow`, `DialogHost.topFill`): a phone page or a full-size
  /// window does; a frame starts under the top bar and does not.
  bool get fillsWindow {
    for (final d in descendantsOf(element)) {
      if (d.widget case FillsWindow(:final fills)) return fills;
    }
    return false;
  }

  /// Whether the dialog is a page over the whole window: a dialog on a phone,
  /// or a [DialogSize.full] one.
  bool get isPage {
    final view = tester.view;
    return frameRect ==
        Offset.zero & (view.physicalSize / view.devicePixelRatio);
  }

  /// The viewport the body scrolls in (the dialog's vertical scroll view);
  /// `null` if the body does not scroll.
  Rect? get bodyViewport {
    for (final d in descendantsOf(_dialogElement)) {
      final w = d.widget;
      if (w is SingleChildScrollView && w.scrollDirection == Axis.vertical) {
        return tester.getRect(elementFinder(d, 'прокручування змісту'));
      }
    }
    return null;
  }

  /// The box of the title [text] as it is laid out (the header of a page
  /// of a phone wraps it in its width).
  Rect titleRect(String text) {
    for (final d in descendantsOf(_dialogElement)) {
      if (d.widget case Text(:final data) when data == text) {
        return tester.getRect(elementFinder(d, 'заголовок «$text»'));
      }
    }
    throw HarnessFailure('$description: немає заголовка «$text».');
  }

  /// The painted box of the label [text] of a field of the dialog (a
  /// floating label: where it is drawn over the border).
  Rect labelRect(String text) {
    for (final d in descendantsOf(_dialogElement)) {
      if (d.widget case Text(:final data) when data == text) {
        if (d.findAncestorWidgetOfExactType<InputDecorator>() != null) {
          return tester.getRect(elementFinder(d, 'підпис «$text»'));
        }
      }
    }
    throw HarnessFailure('$description: немає підпису поля «$text».');
  }

  /// The body of the dialog (`child`).
  WidgetHarness get body => child(
    WidgetHarness.kind,
    _current((d) => d.child, 'зміст діалогу'),
    'зміст',
  );

  /// The dismiss button («Скасувати», «Закрити» or its own label), found by
  /// `action:dismiss` or, without semantics, by its label.
  ButtonHarness get dismissButton => byId(
    ButtonHarness.kind,
    'action:dismiss',
    fallback: ComputedFinder(() {
      if (!exists) return const [];
      final d = _dialog;
      if (d.dismiss == DialogDismiss.none) return const [];
      final label = d.dismissLabel ?? d.dismiss.label;
      for (final e in descendantsOf(_dialogElement)) {
        if (e.widget is TextButton &&
            (d.dismissKey == null || e.widget.key == d.dismissKey) &&
            textsUnder(e).join(' ') == label) {
          return [e];
        }
      }
      return const [];
    }, 'кнопка відмови'),
  );

  /// The text the dialog exposes to the semantics tree as its heading
  /// (`Semantics(header: true)`); `null` if none.
  String? get heading {
    if (!exists) return null;
    for (final e in descendantsOf(_dialogElement)) {
      if (e.widget case Semantics(:final properties)
          when properties.header ?? false) {
        return textsUnder(e).join(' ');
      }
    }
    return null;
  }

  /// The primary action (`FilledButton` or `DangerButton`).
  ButtonHarness get primaryButton => child(
    ButtonHarness.kind,
    ComputedFinder(() {
      if (!exists) return const [];
      for (final e in descendantsOf(_dialogElement)) {
        if (e.widget.key != DialogPrimary.slotKey) continue;
        for (final b in descendantsOf(e)) {
          if (b.widget is ButtonStyleButton) return [b];
        }
      }
      return const [];
    }, 'головна дія'),
    'головна дія',
  );

  /// The secondary actions, in order.
  List<ButtonHarness> get actionButtons => [
    for (var i = 0; i < _dialog.actions.length; i++)
      child(
        ButtonHarness.kind,
        _current(
          (d) => i < d.actions.length ? d.actions[i] : null,
          'дія №${i + 1}',
        ),
        'дія №${i + 1}',
      ),
  ];

  /// The buttons of the action row in their order (dismiss, actions,
  /// primary).
  List<String> get actionRowLabels => [
    if (dismissButton.exists) dismissButton.label,
    for (final a in actionButtons) a.label,
    if (primaryButton.exists) primaryButton.label,
  ];

  /// The cross «Закрити (Esc)» in the header.
  ToolbarIconButtonHarness get closeButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('dialog-close'));

  /// A plain `TextField` of the dialog by its label.
  TextFieldHarness textFieldLabelled(String label) => textField(label);

  /// Clicks the dismiss button.
  Future<void> dismiss() => dismissButton.tap();

  /// Clicks the primary action.
  Future<void> confirm() => primaryButton.tap();

  /// Ctrl+Enter in the dialog (`onSubmit`); the focus is moved into the
  /// dialog first when it is elsewhere.
  Future<void> submit() async {
    await _focusInside();
    await keys.submit();
  }

  /// Esc: the dialog closes with `null`.
  Future<void> close() async {
    await _focusInside();
    await keys.escape();
  }

  Future<void> _focusInside() async {
    if (!hasFocus) await focus();
  }
}
