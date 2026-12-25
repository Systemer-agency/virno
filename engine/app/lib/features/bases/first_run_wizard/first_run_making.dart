import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';

/// Shown while the database is being created: what is done, what is in progress
/// and what is next, with a moving line. The stages are those of the program
/// (the password, the database, the sign-in), not a guess of the time.
class FirstRunMaking extends StatelessWidget {
  const FirstRunMaking({
    super.key,
    required this.stages,
    required this.current,
    this.note,
  });

  final List<String> stages;

  /// The 0-based number of the running stage.
  final int current;

  /// How long it may take, when it may take long.
  final String? note;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Semantics(
      liveRegion: true,
      child: Column(
        key: const Key('first-run-making'),
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const BusyBar(busy: true),
          const SizedBox(height: DsSpace.xl),
          for (final (i, stage) in stages.indexed)
            Padding(
              padding: const EdgeInsets.only(bottom: DsSpace.lg),
              child: Row(
                children: [
                  // A stage that is done gets the check mark, written as it ends.
                  StatusGlyph(
                    i < current
                        ? DsIcons.check
                        : i == current
                        ? DsIcons.arrowRight
                        : DsIcons.circle,
                    size: DsSize.iconLg,
                    color: i <= current
                        ? scheme.primary
                        : scheme.outlineVariant,
                  ),
                  const SizedBox(width: DsSpace.lg),
                  Expanded(
                    child: Text(
                      stage,
                      style: i == current
                          ? DsText.strong(context)
                          : DsText.muted(context),
                    ),
                  ),
                ],
              ),
            ),
          if (note case final note?)
            Text(note, style: DsText.captionMuted(context)),
        ],
      ),
    );
  }
}
