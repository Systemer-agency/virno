import 'dart:async';
import 'dart:math' as math;

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../helper_avatar/helper_avatar.dart';
import '../helper_chat.dart';
import 'helper_answer.dart';

/// The size of the face beside an answer.
const _face = 24.0;

/// What was said: the questions to the right, the answers to the left with the
/// face of the helper, and what may be asked next.
class HelperMessages extends ConsumerWidget {
  const HelperMessages({
    super.key,
    required this.chat,
    required this.lastQuestion,
    required this.onAsk,
  });

  final HelperChatState chat;

  /// Goes to the last question: an answer is read from it.
  final GlobalKey lastQuestion;
  final ValueChanged<String> onAsk;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final last = chat.entries.lastIndexWhere((e) => e is ChatQuestion);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (i, entry) in chat.entries.indexed) ...[
          if (i > 0) const SizedBox(height: DsSpace.lg),
          KeyedSubtree(
            key: i == last ? lastQuestion : ValueKey(i),
            child: switch (entry) {
              ChatQuestion() => _Question(entry),
              ChatAnswer() => _Said(
                mood: entry.asksBack ? AvatarMood.unsure : AvatarMood.calm,
                child: _Bubble(child: HelperAnswer(entry)),
              ),
              ChatFailure() => _Said(
                mood: entry.offline ? AvatarMood.away : AvatarMood.concerned,
                child: NoticeBanner(
                  key: const Key('helper-failure'),
                  tone: StatusTone.warning,
                  text: entry.text,
                  actions: [
                    if (entry.canRetry && i == chat.entries.length - 1)
                      keyedAction(
                        TextButton(
                          key: const Key('helper-retry'),
                          onPressed: () => unawaited(
                            ref.read(helperChatProvider.notifier).retry(),
                          ),
                          child: const Text('Повторити'),
                        ),
                      ),
                  ],
                ),
              ),
            },
          ),
        ],
        if (chat.thinking) ...[
          const SizedBox(height: DsSpace.lg),
          _Said(
            mood: AvatarMood.thinking,
            child: _Bubble(child: _Thinks(step: chat.steps.lastOrNull)),
          ),
        ],
        if (chat.last case ChatAnswer(:final next)
            when next.isNotEmpty && !chat.thinking)
          Padding(
            padding: const EdgeInsets.only(
              left: _face + DsSpace.md,
              top: DsSpace.md,
            ),
            child: HelperQuestions(
              questions: [
                for (final (i, q) in next.indexed)
                  (id: 'next-$i', label: q, question: q),
              ],
              onAsk: onAsk,
            ),
          ),
      ],
    );
  }
}

/// Questions to ask with one press: what the person may want next.
class HelperQuestions extends StatelessWidget {
  const HelperQuestions({
    super.key,
    required this.questions,
    required this.onAsk,
  });

  /// Each question under the name of its button.
  final List<({String id, String label, String question})> questions;
  final ValueChanged<String> onAsk;

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: DsSpace.md,
    runSpacing: DsSpace.md,
    children: [
      for (final q in questions)
        keyedAction(
          ActionChip(
            key: Key('helper-${q.id}'),
            // A question of the model may be longer than the window is wide.
            label: Text(q.label, maxLines: 3, softWrap: true),
            shape: const StadiumBorder(),
            onPressed: () => onAsk(q.question),
          ),
        ),
    ],
  );
}

/// The corners of a bubble: the one towards who speaks is small.
BorderRadius _corners(BuildContext context, {required bool ofPerson}) {
  final shape = DsShape.of(context);
  final far = Radius.circular(shape.radiusCard);
  final near = Radius.circular(shape.radiusMark);
  return BorderRadius.only(
    topLeft: ofPerson ? far : near,
    topRight: far,
    bottomLeft: far,
    bottomRight: ofPerson ? near : far,
  );
}

/// What the person asked, with the files over it.
class _Question extends StatelessWidget {
  const _Question(this.question);

  final ChatQuestion question;

  static const _widest = 0.85;
  static const _picture = 80.0;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Align(
      alignment: Alignment.centerRight,
      child: FractionallySizedBox(
        widthFactor: _widest,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            if (question.files.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(bottom: DsSpace.xs),
                child: Wrap(
                  spacing: DsSpace.xs,
                  runSpacing: DsSpace.xs,
                  alignment: WrapAlignment.end,
                  children: [
                    for (final f in question.files)
                      switch (f.picture) {
                        final picture? => ClipRRect(
                          borderRadius: BorderRadius.circular(
                            DsShape.of(context).radiusControl,
                          ),
                          child: Image.memory(
                            picture,
                            width: _picture,
                            height: _picture,
                            fit: BoxFit.cover,
                            semanticLabel: f.name,
                            errorBuilder: (_, _, _) => HelperFileName(f.name),
                          ),
                        ),
                        null => HelperFileName(f.name),
                      },
                  ],
                ),
              ),
            if (question.text.isNotEmpty)
              DecoratedBox(
                decoration: BoxDecoration(
                  color: scheme.primary,
                  borderRadius: _corners(context, ofPerson: true),
                ),
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: DsSpace.lg,
                    vertical: DsSpace.md,
                  ),
                  child: SelectableText(
                    question.text,
                    semanticsLabel: question.text,
                    style: DsText.body(context)
                        .copyWith(color: scheme.onPrimary),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// The name of a file beside a question.
class HelperFileName extends StatelessWidget {
  const HelperFileName(this.name, {super.key, this.onRemove});

  final String name;
  final VoidCallback? onRemove;

  static const _widest = 200.0;

  @override
  Widget build(BuildContext context) {
    final remove = onRemove;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: Theme.of(context).colorScheme.surfaceContainerHigh,
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusControl),
      ),
      child: Padding(
        padding: EdgeInsets.only(
          left: DsSpace.md,
          right: remove == null ? DsSpace.md : 0,
          top: remove == null ? DsSpace.xs : 0,
          bottom: remove == null ? DsSpace.xs : 0,
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            const Icon(DsIcons.attach, size: DsSize.iconMd),
            const SizedBox(width: DsSpace.xs),
            Flexible(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: _widest),
                child: Text(
                  name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: DsText.caption(context),
                ),
              ),
            ),
            if (remove != null)
              ToolbarIconButton(
                icon: DsIcons.close,
                tooltip: 'Прибрати «$name»',
                dense: true,
                touchTarget: true,
                onPressed: remove,
              ),
          ],
        ),
      ),
    );
  }
}

/// What the helper says, beside its face.
class _Said extends StatelessWidget {
  const _Said({required this.mood, required this.child});

  final AvatarMood mood;
  final Widget child;

  @override
  Widget build(BuildContext context) => Row(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      // One of them moves: the face in the head of the window.
      ExcludeSemantics(
        child: HelperAvatar(size: _face, mood: mood, still: true),
      ),
      const SizedBox(width: DsSpace.md),
      Flexible(child: child),
    ],
  );
}

class _Bubble extends StatelessWidget {
  const _Bubble({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: Theme.of(context).colorScheme.surfaceContainerLow,
      borderRadius: _corners(context, ofPerson: false),
    ),
    child: Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: DsSpace.lg,
        vertical: DsSpace.md,
      ),
      child: child,
    ),
  );
}

/// Three dots that jump one after another, and what the helper is looking at.
class _Thinks extends StatefulWidget {
  const _Thinks({this.step});

  final String? step;

  @override
  State<_Thinks> createState() => _ThinksState();
}

class _ThinksState extends State<_Thinks> with SingleTickerProviderStateMixin {
  late final _jumps = AnimationController(
    vsync: this,
    duration: DsDuration.avatarWork,
  );

  static const _dots = 3;
  static const _dot = 6.0;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (DsMotion.of(context, DsDuration.avatarWork) == Duration.zero) {
      _jumps
        ..stop()
        ..value = 0;
    } else if (!_jumps.isAnimating) {
      unawaited(_jumps.repeat());
    }
  }

  @override
  void dispose() {
    _jumps.dispose();
    super.dispose();
  }

  /// How high the dot number [i] is, 0…1: two jumps in a turn.
  double _height(int i) =>
      math.max(0, math.sin((_jumps.value * 2 - i * 0.15) * 2 * math.pi));

  @override
  Widget build(BuildContext context) {
    final color = Theme.of(context).colorScheme.onSurfaceVariant;
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        ExcludeSemantics(
          child: AnimatedBuilder(
            animation: _jumps,
            builder: (context, _) => Row(
              children: [
                for (var i = 0; i < _dots; i++)
                  Padding(
                    padding: const EdgeInsets.only(right: DsSpace.xxs),
                    child: Transform.translate(
                      offset: Offset(0, -DsSpace.xs * _height(i)),
                      child: DecoratedBox(
                        decoration: ShapeDecoration(
                          color: color,
                          shape: const CircleBorder(),
                        ),
                        child: const SizedBox.square(dimension: _dot),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
        const SizedBox(width: DsSpace.md),
        Flexible(
          child: Text(
            widget.step ?? 'Помічник думає',
            style: DsText.muted(context),
          ),
        ),
      ],
    );
  }
}
