import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../buttons/toolbar_icon_button/toolbar_icon_button.dart';
import '../../feedback/data_switcher/data_switcher.dart';
import '../../icons/ds_icons.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../../tokens/ds_tone.dart';
import '../ink_cell/ink_cell.dart';
import '../page_style.dart';

/// What a [SignalTile] currently shows.
enum SignalTileState {
  /// The number and the sentence that explains it.
  value,

  /// The server could not count it: the reason and «Повторити».
  failed,
}

/// A line of «Потребує уваги» of the workplace of a section («Робоче місце
/// розділу»): a number on a small block of its [tone], the name and one sentence
/// under it («на 184 560,00 грн, найстаріший — 12 днів»). A click, Enter or Space
/// opens what the number counts; Shift+F1 or «ⓘ» explains what it counts. The
/// lines stand side by side as small tiles (`CellTiles` of `AttentionBlock`), which
/// draws their edges.
///
/// A line appears only for what has been counted: a signal still being counted
/// is named in the block's quiet line instead of getting an empty line that might
/// disappear on a zero. The tone never carries the meaning alone: the sentence
/// from the server says «прострочено».
class SignalTile extends StatelessWidget {
  const SignalTile({
    super.key,
    required this.label,
    this.count,
    this.text,
    this.tone = StatusTone.neutral,
    this.failure,
    this.onPressed,
    this.onRetry,
    this.explain,
    this.onExplain,
    this.focusNode,
    this.semanticsId,
    this.row = false,
  });

  final String label;

  /// `null` when it could not be counted ([failure] says why).
  final int? count;

  /// The sentence under the name, the server's.
  final String? text;
  final StatusTone tone;

  /// Why the number could not be computed (the text from the server); the tile
  /// then says so and offers [onRetry].
  final String? failure;
  final VoidCallback? onPressed;
  final VoidCallback? onRetry;

  /// What the signal counts: the tooltip of «ⓘ».
  final String? explain;

  /// Shift+F1 and «ⓘ»: the card «що рахує показник».
  final VoidCallback? onExplain;
  final FocusNode? focusNode;

  /// `tile:signal.<code>`.
  final String? semanticsId;

  /// Whether the line is for a finger (a phone): at least [DsWorkspace.touchRow]
  /// high, with a chevron «›» if it opens something, and the name and the sentence
  /// at most two lines each (the whole text is in «що рахує» and in the label read
  /// aloud).
  final bool row;

  /// The number as the badge shows it: digits in groups of three («1 234»), or
  /// «9 999+» above [DsWorkspace.signalCountMax].
  static String countText(int count) {
    String grouped(int n) {
      final digits = '$n';
      final out = StringBuffer();
      for (var i = 0; i < digits.length; i++) {
        if (i > 0 && (digits.length - i) % 3 == 0) out.write('\u00a0');
        out.write(digits[i]);
      }
      return out.toString();
    }

    return count > DsWorkspace.signalCountMax
        ? '${grouped(DsWorkspace.signalCountMax)}+'
        : grouped(count);
  }

  /// The shortcut for «що рахує» (the same key that explains a number).
  static const explainKey = SingleActivator(LogicalKeyboardKey.f1, shift: true);

  SignalTileState get state =>
      failure != null ? SignalTileState.failed : SignalTileState.value;

  String get _semanticLabel => switch (state) {
    SignalTileState.failed => '$label: не вдалося порахувати',
    SignalTileState.value => [
      '$label: $count',
      if (text case final t? when t.isNotEmpty) t,
    ].join('. '),
  };

  @override
  Widget build(BuildContext context) {
    final state = this.state;
    final tile = _line(context, state);
    final keyed = onExplain == null
        ? tile
        : CallbackShortcuts(bindings: {explainKey: onExplain!}, child: tile);
    return withSemanticsId(
      semanticsId,
      Semantics(label: _semanticLabel, child: keyed),
    );
  }

  /// The «ⓘ» button that explains what the signal counts; for a finger it is a
  /// square of [DsSize.touchTarget].
  Widget? _explainButton() => explain != null || onExplain != null
      ? ToolbarIconButton(
          key: const Key('signal-explain'),
          icon: DsIcons.info,
          tooltip: explain ?? 'Що рахує цей показник',
          dense: true,
          touchTarget: true,
          inTabOrder: false,
          onPressed: onExplain,
        )
      : null;

  Widget? _retryButton(SignalTileState state) =>
      state == SignalTileState.failed && onRetry != null
      ? TextButton(
          key: const Key('signal-retry'),
          onPressed: onRetry,
          child: const Text('Повторити'),
        )
      : null;

  Widget _line(BuildContext context, SignalTileState state) {
    final opens = onPressed != null && state == SignalTileState.value;
    return Material(
      type: MaterialType.transparency,
      child: InkCell(
        focusNode: focusNode,
        radius: DsShape.of(context).radiusControl,
        onTap: state == SignalTileState.value ? onPressed : null,
        // The line is focusable in every state, so Tab and the arrows also reach
        // «Повторити» on a failed one.
        canRequestFocus: true,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            minHeight: row
                ? DsWorkspace.touchRow
                : DsWorkspace.signalLineHeight,
          ),
          child: Padding(
            padding: EdgeInsetsDirectional.fromSTEB(
              DsSpace.lg,
              row ? DsSpace.lg : DsSpace.md,
              row ? DsSpace.lg : DsSpace.sm,
              row ? DsSpace.lg : DsSpace.md,
            ),
            child: Row(
              children: [
                DsDataSwitcher(state: state, child: _number(context, state)),
                const SizedBox(width: DsSpace.lg),
                Expanded(child: _texts(context, state)),
                ?_retryButton(state),
                ?_explainButton(),
                if (row && opens)
                  Icon(
                    DsIcons.chevronRight,
                    key: const Key('signal-chevron'),
                    size: DsSize.iconLg,
                    color: Theme.of(context).colorScheme.onSurfaceVariant,
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  /// The number in tabular figures on a block of the tone, at the end of its
  /// column, as the figures of a register. If computing it failed, an error icon
  /// is shown.
  Widget _number(BuildContext context, SignalTileState state) {
    final scheme = Theme.of(context).colorScheme;
    final tone = state == SignalTileState.failed ? StatusTone.error : this.tone;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: scheme.toneContainer(tone),
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusMark),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: DsSpace.sm),
        child: ConstrainedBox(
          constraints: const BoxConstraints(
            minWidth: DsWorkspace.signalNumberMin,
            minHeight: DsWorkspace.signalNumberBlock,
          ),
          child: Center(
            widthFactor: 1,
            heightFactor: 1,
            child: switch (state) {
              SignalTileState.failed => Icon(
                DsIcons.error,
                size: DsSize.iconMd,
                color: scheme.onToneContainer(tone),
              ),
              SignalTileState.value => Text(
                countText(count!),
                key: const Key('signal-count'),
                maxLines: 1,
                style: DsText.title(context).copyWith(
                  color: scheme.onToneContainer(tone),
                  fontFeatures: DsFont.tabularFigures,
                ),
              ),
            },
          ),
        ),
      ),
    );
  }

  Widget _texts(BuildContext context, SignalTileState state) {
    final lines = row ? 2 : DsWorkspace.signalTextLines;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(
          label,
          style: DsText.strong(context),
          maxLines: DsWorkspace.signalLabelLines,
          overflow: TextOverflow.ellipsis,
        ),
        DsDataSwitcher(
          state: state,
          child: switch (state) {
            SignalTileState.failed => Tooltip(
              message: failure ?? '',
              child: Text(
                'Не вдалося порахувати',
                key: const Key('signal-text'),
                style: DsText.captionMuted(context),
                maxLines: lines,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            SignalTileState.value => Tooltip(
              message: row ? '' : text ?? '',
              waitDuration: DsDuration.tooltipWait,
              child: Text(
                text ?? '',
                key: const Key('signal-text'),
                style: DsText.captionMuted(context),
                maxLines: lines,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          },
        ),
      ],
    );
  }
}
