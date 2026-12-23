import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';

/// The look of a Material button.
enum ButtonLook { filled, outlined, text, elevated, icon, menuItem }

bool _isMaterialButton(Widget w) =>
    // Counts only the public `ButtonStyleButton`s: an `IconButton` builds its
    // own private one (Material 3), and that must count as one button, not two.
    w is FilledButton ||
    w is OutlinedButton ||
    w is TextButton ||
    w is ElevatedButton ||
    w is IconButton ||
    w is MenuItemButton ||
    w is SubmenuButton ||
    w is PopupMenuItem ||
    // A menu button with its own look (`child:`), such as «Варіанти» of a
    // report, has `action:<key>` like any button. Without a child it builds an
    // `IconButton`, and that one is the button.
    (w is PopupMenuButton && w.child != null);

/// Drives any button: `FilledButton`, `OutlinedButton`, `TextButton` (and their
/// `.icon`), `IconButton`, a menu entry (`MenuItemButton`, `SubmenuButton`,
/// `PopupMenuItem`), a `PopupMenuButton` with its own look, and the
/// design-system components built on them.
class ButtonHarness extends Harness {
  ButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ButtonHarness>(
    'кнопка',
    _isMaterialButton,
    ButtonHarness.new,
  );

  /// The Material button: the root or the first one inside it.
  Element get _material {
    final e = element;
    if (_isMaterialButton(e.widget)) return e;
    for (final d in descendantsOf(e)) {
      if (_isMaterialButton(d.widget)) return d;
    }
    throw HarnessFailure('$description: усередині немає кнопки Material.');
  }

  Widget get _button => _material.widget;

  /// The label as the user reads it («Записати (Ctrl+S)»).
  String get label => textsUnder(_material).join(' ');

  @override
  bool get isEnabled {
    if (!exists) return false;
    return switch (_button) {
      final ButtonStyleButton b => b.enabled,
      final IconButton b => b.onPressed != null,
      final MenuItemButton b => b.onPressed != null,
      final SubmenuButton b => b.menuChildren.isNotEmpty,
      final PopupMenuItem<Object?> b => b.enabled,
      final PopupMenuButton<Object?> b => b.enabled,
      _ => true,
    };
  }

  /// The tooltip of an icon button (its only name), or of a `Tooltip`
  /// around the button (the reason of a disabled action).
  String? get tooltip {
    final b = _button;
    if (b is IconButton && b.tooltip != null) return b.tooltip;
    // Finds the nearest `Tooltip` above the button, as long as it wraps this
    // button alone. A `Tooltip` builds many widgets around its child (more with
    // every Flutter release), but none of them lays out several children, so a
    // row, a wrap or a stack in between means the tooltip belongs to something
    // bigger.
    String? around;
    _material.visitAncestorElements((a) {
      final w = a.widget;
      if (w is Tooltip) {
        around = w.message;
        return false;
      }
      return a is! MultiChildRenderObjectElement && !_isMaterialButton(w);
    });
    return around;
  }

  ButtonLook get look => switch (_button) {
    FilledButton() => ButtonLook.filled,
    OutlinedButton() => ButtonLook.outlined,
    TextButton() => ButtonLook.text,
    ElevatedButton() => ButtonLook.elevated,
    IconButton() => ButtonLook.icon,
    _ => ButtonLook.menuItem,
  };

  /// The button has `autofocus` (Enter in a dialog presses it).
  bool get hasAutofocus => switch (_button) {
    final ButtonStyleButton b => b.autofocus,
    final IconButton b => b.autofocus,
    final MenuItemButton b => b.autofocus,
    _ => false,
  };

  /// The fill and the text colour the button paints now (its `Material`).
  Color? get backgroundColor => _materialOf()?.color;
  Color? get foregroundColor => _materialOf()?.textStyle?.color;

  Material? _materialOf() {
    for (final d in descendantsOf(_material)) {
      if (d.widget is Material) return d.widget as Material;
    }
    return null;
  }

  /// The shape the button paints (radius checks).
  ShapeBorder? get shape => _materialOf()?.shape;

  /// The size of the Material button (also when the root is a wrapper).
  Size get buttonSize => tester.getSize(elementFinder(_material, description));
  Rect get buttonRect => tester.getRect(elementFinder(_material, description));

  /// Whether a progress spinner replaces the icon.
  bool get isBusy => descendantsOf(element).any((e) => e.widget is DsSpinner);

  /// The size of the button's icon (18 px by the theme).
  double? get iconSize {
    for (final d in descendantsOf(_material)) {
      final w = d.widget;
      if (w is Icon) {
        return w.size ??
            d.getInheritedWidgetOfExactType<IconTheme>()?.data.size;
      }
    }
    return null;
  }

  @override
  Future<void> tap() async {
    if (!exists) {
      throw HarnessFailure(
        'Не вдалося натиснути: не знайдено $description.${absentHint()}',
      );
    }
    await tester.tap(elementFinder(_material, description));
    await settle();
  }
}

/// The menu open on the screen: `MenuAnchor` / `SubmenuButton` entries and
/// `PopupMenuButton` items (they live in the overlay).
class MenuHarness extends Harness {
  MenuHarness(WidgetTester tester)
    : super(tester, ScreenHarness(tester).root, 'відкрите меню');

  static bool _isEntry(Widget w) =>
      w is MenuItemButton || w is SubmenuButton || w is PopupMenuItem;

  static const _entry = HarnessKind<ButtonHarness>(
    'пункт меню',
    _isEntry,
    ButtonHarness.new,
  );

  /// The entries shown, in order.
  List<ButtonHarness> get entries => all(_entry);

  /// The labels of the entries.
  List<String> get labels => [for (final e in entries) e.label];

  /// The entry with [key].
  ButtonHarness item(Key key) => byKey(_entry, key);

  /// The entry whose label is [label] or starts with it: «Позначити на
  /// вилучення» also finds a label that ends with its key.
  ButtonHarness entry(String label) => where(
    _entry,
    (e) => e.label == label || e.label.startsWith(label),
    what: '«$label»',
  );

  /// Whether a menu is open.
  bool get isOpen => count(_entry) > 0;

  /// Presses the entry with [key].
  Future<void> choose(Key key) => item(key).tap();
}

/// Lookups of buttons, in any harness.
extension ButtonLookup on Harness {
  /// The button with [key] (on the Material button, where the design system
  /// puts it). It is found first by its semantics identifier (`action:<id>` for
  /// `Key('action-<id>')`, `action:<key>` for a design-system button), and by
  /// the key if it has none (a plain Material button of a screen).
  ButtonHarness button(Key key) {
    final id = buttonIdOf(key);
    if (id == null) return byKey(ButtonHarness.kind, key);
    return byId(
      ButtonHarness.kind,
      id,
      fallback: byKey(ButtonHarness.kind, key).root,
    );
  }

  /// The semantics identifier of the button with [key], if it can have
  /// one.
  static String? buttonIdOf(Key key) => switch (keyName(key)) {
    final name? when name.startsWith('action-') =>
      'action:${name.substring('action-'.length)}',
    _ => actionIdOf(key),
  };

  /// The first button whose label is [label].
  ButtonHarness buttonLabelled(String label) => where(
    ButtonHarness.kind,
    (b) => b.label == label,
    what: 'з підписом «$label»',
  );

  /// The first button with the tooltip [tooltip] (an icon button: its only
  /// name).
  ButtonHarness buttonWithTooltip(String tooltip) => where(
    ButtonHarness.kind,
    (b) => b.tooltip == tooltip,
    what: 'з підказкою «$tooltip»',
  );

  /// The labels (or the tooltips) of the buttons, in order.
  List<String> get buttonLabels => [
    for (final b in all(ButtonHarness.kind))
      b.label.isEmpty ? (b.tooltip ?? '') : b.label,
  ];
}
