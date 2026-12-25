import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/models/api_docs.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/error_view/error_view.dart';
import 'api_docs_labels.dart';
import '../../core/ui/actions/app_commands.dart';

/// Parts shared by the pages of «Опис API»: a body to read with the keyboard,
/// machine text with «Скопіювати» and the marks of a method.

/// Ctrl+C copies the name of the row under the cursor (a method, a `ref`).
const copyShortcut = PrimaryActivator(LogicalKeyboardKey.keyC);

/// Copies [text] and reports it with [message].
Future<void> copyApiText(
  BuildContext context,
  String text,
  String message,
) async {
  await Clipboard.setData(ClipboardData(text: text));
  if (context.mounted) showInfoSnack(context, message);
}

/// [value] as indented JSON, the way an example or a template is read.
String prettyJson(Object? value) =>
    const JsonEncoder.withIndent('  ').convert(value);

/// A page body for reading: [children] stacked in the page gutter. When the
/// keyboard is on the body itself, ↑ ↓ PgUp PgDn Home End scroll it; the tables
/// and trees inside are Tab stops and keep their own keys.
class ApiDocsReading extends StatefulWidget {
  const ApiDocsReading({super.key, required this.children, this.focusNode});

  final List<Widget> children;

  /// The focus node of the body: the main part of a page gets the frame's one
  /// (`ApiDocsFrame.mainFocusOf`).
  final FocusNode? focusNode;

  /// How far an arrow key scrolls.
  static const double lineStep = 3 * DsLineHeight.body;

  /// The share of the visible area that PgUp / PgDn scroll by.
  static const double pageShare = 0.9;

  @override
  State<ApiDocsReading> createState() => _ApiDocsReadingState();
}

class _ApiDocsReadingState extends State<ApiDocsReading> {
  final _scroll = ScrollController();
  FocusNode? _ownFocus;

  FocusNode get _focus =>
      widget.focusNode ??
      (_ownFocus ??= FocusNode(debugLabel: 'apiDocs.reading'));

  @override
  void dispose() {
    _scroll.dispose();
    _ownFocus?.dispose();
    super.dispose();
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    // This applies only to the body itself: a table inside moves its own
    // cursor.
    if (!node.hasPrimaryFocus || !_scroll.hasClients) {
      return KeyEventResult.ignored;
    }
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    // Ctrl+PgDn and Alt+PgDn switch the tabs, Alt+← goes back.
    final keyboard = HardwareKeyboard.instance;
    if (keyboard.isControlPressed ||
        keyboard.isAltPressed ||
        keyboard.isMetaPressed) {
      return KeyEventResult.ignored;
    }
    final position = _scroll.position;
    final page = position.viewportDimension * ApiDocsReading.pageShare;
    final target = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowDown => position.pixels + ApiDocsReading.lineStep,
      LogicalKeyboardKey.arrowUp => position.pixels - ApiDocsReading.lineStep,
      LogicalKeyboardKey.pageDown => position.pixels + page,
      LogicalKeyboardKey.pageUp => position.pixels - page,
      LogicalKeyboardKey.home => position.minScrollExtent,
      LogicalKeyboardKey.end => position.maxScrollExtent,
      _ => null,
    };
    if (target == null) return KeyEventResult.ignored;
    _scroll.jumpTo(
      target.clamp(position.minScrollExtent, position.maxScrollExtent),
    );
    return KeyEventResult.handled;
  }

  // Gives the body its own node in the semantics tree: on the web the browser
  // moves its keyboard focus only to a focusable element, and the body would
  // otherwise have none, so the keyboard would go to the search field instead.
  // The texts inside keep their own nodes.
  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    child: Focus(
      focusNode: _focus,
      onKeyEvent: _onKey,
      child: Scrollbar(
        controller: _scroll,
        child: SingleChildScrollView(
          controller: _scroll,
          padding: DsPage.body,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final (i, child) in widget.children.indexed) ...[
                if (i > 0) const SizedBox(height: DsPage.gap),
                child,
              ],
            ],
          ),
        ),
      ),
    ),
  );
}

/// Machine text (the JSON of an example, the params of a recipe step) under
/// a title with «Скопіювати»: selectable, wrapped, never cut.
class ApiCodeBlock extends StatelessWidget {
  const ApiCodeBlock({
    super.key,
    required this.title,
    required this.text,
    required this.copyKey,
    required this.copied,
    this.note,
  });

  final String title;
  final String text;

  /// The key of «Скопіювати» (`action:<key>` in the semantics tree).
  final Key copyKey;

  /// The snack bar text after copying.
  final String copied;

  /// A muted line under the title (where an example comes from).
  final String? note;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        SectionTitle.minor(
          title,
          trailing: [
            ToolbarIconButton(
              key: copyKey,
              dense: true,
              icon: DsIcons.copy,
              tooltip: 'Скопіювати: $title',
              onPressed: () => unawaited(copyApiText(context, text, copied)),
            ),
          ],
        ),
        if (note case final n? when n.isNotEmpty)
          Text(n, style: DsText.captionMuted(context)),
        const SizedBox(height: DsSpace.xs),
        DecoratedBox(
          decoration: BoxDecoration(
            color: scheme.surfaceContainerLow,
            border: Border.all(color: scheme.outlineVariant),
            borderRadius: BorderRadius.circular(
              DsShape.of(context).radiusControl,
            ),
          ),
          child: Padding(
            padding: const EdgeInsets.all(DsSpace.md),
            child: SelectableText(
              text,
              semanticsLabel: text,
              style: DsText.mono(context),
            ),
          ),
        ),
      ],
    );
  }
}

/// The kind, query speed, effect and marks of a method as pills.
class ApiMethodMarks extends StatelessWidget {
  const ApiMethodMarks({
    super.key,
    required this.kind,
    this.speed,
    this.speedRule,
    required this.effect,
    this.effectWire = '',
    this.marks = const [],
  });

  final ApiMethodKind? kind;

  /// Shown only for a query.
  final ApiSpeed? speed;
  final String? speedRule;
  final ApiEffect? effect;
  final String effectWire;
  final List<ApiMark> marks;

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: DsSpace.md,
    runSpacing: DsSpace.xs,
    children: [
      StatusPill(
        key: const Key('api-kind'),
        tone: StatusTone.neutral,
        label: kindLabel(kind),
        tooltip: kindHint(kind),
      ),
      if (speed case final speed? when kind == ApiMethodKind.query)
        StatusPill(
          key: const Key('api-speed'),
          tone: speed == ApiSpeed.fast ? StatusTone.success : StatusTone.info,
          label: speedLabel(speed),
          tooltip: speedHint(speed, rule: speedRule),
        ),
      StatusPill(
        key: const Key('api-effect'),
        tone: effectTone(effect),
        label: effectLabel(effect, wire: effectWire),
        tooltip: effectHint(effect),
      ),
      for (final m in marks)
        StatusPill(
          key: Key('api-mark-${m.name}'),
          tone: m.tone,
          label: m.label,
        ),
    ],
  );
}
