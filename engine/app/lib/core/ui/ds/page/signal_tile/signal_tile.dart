import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../buttons/toolbar_icon_button/toolbar_icon_button.dart';
import '../../feedback/data_switcher/data_switcher.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../../tokens/ds_tone.dart';
import '../page_style.dart';

/// What a [SignalTile] currently shows.
enum SignalTileState {
  /// The number and the sentence that explains it.
  value,

  /// The server could not count it: the reason and «Повторити».
  failed,
}

/// A «Потребує уваги» tile of the workplace of a section («Робоче місце
/// розділу»): a number in a square of its [tone], the name and one sentence
/// under it («на 184 560,00 грн, найстаріший — 12 днів»). A click, Enter or
/// Space opens what the number counts; Shift+F1 or «ⓘ» explains what it counts.
///
/// A tile appears only for what has been counted: a signal still being counted
/// is named in the block's quiet line instead of getting an empty tile that
/// might disappear on a zero. The tile keeps its height in both states. The
/// tone never carries the meaning alone: the sentence from the server says
/// «прострочено».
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

  /// Whether the tile is a row of a list on a phone: at least
  /// [DsWorkspace.touchRow] high, with a chevron «›» if it opens something, and
  /// the name and the sentence at most two lines each (the whole text is in «що
  /// рахує» and in the label read aloud).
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
    final tile = row ? _row(context, state) : _tile(context, state);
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
          icon: Icons.info_outline,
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

  /// The tile of a wider window, [DsWorkspace.signalTileHeight] high in every
  /// state: the tone stripe along its left edge, the number in large tabular
  /// figures beside the name, and the server's sentence under them, in at most
  /// [DsWorkspace.signalTextLines] lines (in full in its tooltip).
  Widget _tile(BuildContext context, SignalTileState state) {
    final scheme = Theme.of(context).colorScheme;
    final tone = state == SignalTileState.failed ? StatusTone.error : this.tone;
    final stripe = tone == StatusTone.neutral
        ? scheme.primary
        : scheme.toneColor(tone);
    return Card(
      margin: EdgeInsets.zero,
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        focusNode: focusNode,
        onTap: state == SignalTileState.value ? onPressed : null,
        // The tile is focusable in every state, so Tab and the arrows also
        // reach «Повторити» on a failed one.
        canRequestFocus: true,
        // At least the height of the token; a longer name or sentence makes the
        // tile taller (never cut across a line), and the row of the grid makes
        // its tiles as high as the tallest one (AttentionBlock).
        child: ConstrainedBox(
          constraints: const BoxConstraints(
            minHeight: DsWorkspace.signalTileHeight,
          ),
          child: DecoratedBox(
            decoration: BoxDecoration(
              border: BorderDirectional(
                start: BorderSide(
                  color: stripe,
                  width: DsWorkspace.signalStripe,
                ),
              ),
            ),
            child: Padding(
              padding: const EdgeInsetsDirectional.fromSTEB(
                DsSpace.lg,
                DsSpace.md,
                DsSpace.xs,
                DsSpace.md,
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.center,
                    children: [
                      DsDataSwitcher(
                        state: state,
                        child: _number(context, state, tone),
                      ),
                      const SizedBox(width: DsSpace.md),
                      // Two lines beside the number, as high as the number.
                      Expanded(
                        child: Text(
                          label,
                          style: DsText.strong(context),
                          maxLines: DsWorkspace.signalLabelLines,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                      ?_retryButton(state),
                      ?_explainButton(),
                    ],
                  ),
                  const SizedBox(height: DsSpace.xxs),
                  Padding(
                    padding: const EdgeInsetsDirectional.only(end: DsSpace.md),
                    child: DsDataSwitcher(
                      state: state,
                      child: _sentence(
                        context,
                        state,
                        lines: DsWorkspace.signalTextLines,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// The number of a tile: large tabular figures in the tone colour (the text
  /// colour for the neutral tone). If computing it failed, an error icon is
  /// shown.
  Widget _number(BuildContext context, SignalTileState state, StatusTone tone) {
    final scheme = Theme.of(context).colorScheme;
    final style = DsText.title(context).copyWith(
      fontSize: DsWorkspace.signalNumberSize,
      fontWeight: DsFontWeight.strong,
      fontFeatures: DsFont.tabularFigures,
    );
    return ConstrainedBox(
      constraints: const BoxConstraints(minWidth: DsWorkspace.signalNumberMin),
      child: switch (state) {
        SignalTileState.failed => Icon(
          Icons.error_outline,
          size: DsSize.iconLg,
          color: scheme.toneColor(StatusTone.error),
        ),
        SignalTileState.value => Text(
          countText(count!),
          key: const Key('signal-count'),
          maxLines: 1,
          style: style.copyWith(
            color: tone == StatusTone.neutral
                ? scheme.onSurface
                : scheme.toneColor(tone),
          ),
        ),
      },
    );
  }

  /// The sentence under the name: the server's, or «Не вдалося порахувати»
  /// with the reason in its tooltip.
  Widget _sentence(
    BuildContext context,
    SignalTileState state, {
    required int lines,
  }) => switch (state) {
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
      message: text ?? '',
      waitDuration: DsDuration.tooltipWait,
      child: Text(
        text ?? '',
        key: const Key('signal-text'),
        style: DsText.captionMuted(context),
        maxLines: lines,
        overflow: TextOverflow.ellipsis,
      ),
    ),
  };

  /// The tile as a row on a phone.
  Widget _row(BuildContext context, SignalTileState state) => Card(
    margin: EdgeInsets.zero,
    clipBehavior: Clip.antiAlias,
    child: InkWell(
      focusNode: focusNode,
      onTap: state == SignalTileState.value ? onPressed : null,
      canRequestFocus: true,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: DsWorkspace.touchRow),
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: DsSpace.lg,
            vertical: DsSpace.lg,
          ),
          child: Row(
            children: [
              DsDataSwitcher(state: state, child: _badge(context, state)),
              const SizedBox(width: DsSpace.lg),
              Expanded(child: _texts(context, state)),
              ?_retryButton(state),
              ?_explainButton(),
              if (onPressed != null && state == SignalTileState.value)
                Icon(
                  Icons.chevron_right,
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

  Widget _badge(BuildContext context, SignalTileState state) {
    final scheme = Theme.of(context).colorScheme;
    final tone = state == SignalTileState.failed ? StatusTone.error : this.tone;
    // A square for a short number, a pill for «1 234» and «9 999+».
    return ConstrainedBox(
      constraints: const BoxConstraints(
        minWidth: DsWorkspace.signalBadge,
        minHeight: DsWorkspace.signalBadge,
        maxHeight: DsWorkspace.signalBadge,
      ),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: scheme.toneContainer(tone),
          borderRadius: BorderRadius.circular(DsShape.of(context).radiusCard),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: DsSpace.sm),
          child: Center(
            widthFactor: 1,
            child: switch (state) {
              SignalTileState.failed => Icon(
                Icons.error_outline,
                size: DsSize.iconMd,
                color: scheme.onToneContainer(tone),
              ),
              SignalTileState.value => Text(
                countText(count!),
                key: const Key('signal-count'),
                maxLines: 1,
                style: DsText.title(context).copyWith(
                  color: scheme.onToneContainer(tone),
                  fontWeight: DsFontWeight.strong,
                  fontFeatures: DsFont.tabularFigures,
                ),
              ),
            },
          ),
        ),
      ),
    );
  }

  Widget _texts(BuildContext context, SignalTileState state) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    mainAxisSize: MainAxisSize.min,
    children: [
      Text(
        label,
        style: DsText.strong(context),
        maxLines: row ? 2 : null,
        overflow: row ? TextOverflow.ellipsis : null,
      ),
      const SizedBox(height: DsSpace.xxs),
      DsDataSwitcher(
        state: state,
        child: switch (state) {
          SignalTileState.failed => Tooltip(
            message: failure ?? '',
            child: Text(
              'Не вдалося порахувати',
              key: const Key('signal-text'),
              style: DsText.captionMuted(context),
            ),
          ),
          SignalTileState.value => Text(
            text ?? '',
            key: const Key('signal-text'),
            style: DsText.captionMuted(context),
            maxLines: row ? 2 : null,
            overflow: row ? TextOverflow.ellipsis : null,
          ),
        },
      ),
    ],
  );
}
