import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/tab_order.dart';

/// The card shared by all steps of [FirstRunWizard]: at the top the logo and
/// «Крок 2 з 4» with the line of the steps, then the question of the step, its
/// body (the only part that scrolls) and the buttons at the bottom. The card
/// has the same size on every step, so the main button never moves and never
/// ends up below the edge of the window; in a phone window the card is the
/// window.
class FirstRunFrame extends StatelessWidget {
  const FirstRunFrame({
    super.key,
    required this.title,
    required this.icon,
    required this.child,
    this.lead,
    this.name,
    this.step = 0,
    this.steps = 0,
    this.actions = const [],
    this.foot,
  });

  static const double width = 680;

  /// The card height in a window tall enough for it.
  static const double height = 660;

  /// The question or the task of the step.
  final String title;
  final IconData icon;

  /// One or two sentences under the title: what for.
  final String? lead;

  /// What is being made when it is not the first start («Нова база»), before
  /// «Крок 1 з 3».
  final String? name;

  /// The step number, starting from 1; 0 shows no step count.
  final int step;
  final int steps;

  /// Icon buttons at the end of the top line.
  final List<Widget> actions;

  final Widget child;

  /// The row of buttons; `null` for none (while the database is being created).
  final Widget? foot;

  @override
  Widget build(BuildContext context) {
    final compact = DsBreakpoint.isCompactWindow(MediaQuery.sizeOf(context));
    final content = _content(context, compact ? DsSpace.xl : DsSpace.xxl);
    if (compact) return SafeArea(child: content);
    return LayoutBuilder(
      builder: (context, constraints) => Center(
        child: Padding(
          padding: const EdgeInsets.all(DsSpace.xl),
          child: SizedBox(
            width: width,
            height: math.min(height, constraints.maxHeight),
            child: Card(
              margin: EdgeInsets.zero,
              clipBehavior: Clip.antiAlias,
              child: content,
            ),
          ),
        ),
      ),
    );
  }

  Widget _content(BuildContext context, double side) {
    final lead = this.lead;
    // Tab order: what the step asks, then its buttons, and the frame last.
    final column = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: EdgeInsets.fromLTRB(side, DsSpace.xl, side, 0),
          child: Row(
            children: [
              BrandWordmark(
                key: const Key('first-run-logo'),
                label: BrandLogo.name,
                height: 22,
                color: BrandLogo.colorOnSurface(context),
                tickColor: BrandLogo.tickOnSurface(context),
              ),
              const SizedBox(width: DsSpace.lg),
              Expanded(
                child: Text(
                  [?name, if (steps > 0) 'Крок $step з $steps'].join(' · '),
                  key: const Key('first-run-counter'),
                  textAlign: TextAlign.end,
                  style: DsText.muted(context),
                ),
              ),
              TabOrder.part(
                3,
                Row(mainAxisSize: MainAxisSize.min, children: actions),
              ),
            ],
          ),
        ),
        if (steps > 0)
          Padding(
            padding: EdgeInsets.fromLTRB(side, DsSpace.lg, side, 0),
            child: _StepsLine(step: step, steps: steps),
          ),
        const SizedBox(height: DsSpace.md),
        Expanded(
          child: TabOrder.part(
            1,
            SingleChildScrollView(
              key: Key('first-run-body-$step'),
              padding: EdgeInsets.fromLTRB(side, DsSpace.lg, side, DsSpace.lg),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    children: [
                      IconMark(icon, size: DsSize.control),
                      const SizedBox(width: DsSpace.lg),
                      Expanded(
                        child: Text(
                          title,
                          key: const Key('first-run-title'),
                          style: DsText.display(context),
                        ),
                      ),
                    ],
                  ),
                  if (lead != null) ...[
                    const SizedBox(height: DsSpace.md),
                    Text(lead),
                  ],
                  const SizedBox(height: DsSpace.xl),
                  child,
                ],
              ),
            ),
          ),
        ),
        if (foot case final foot?) ...[
          const Divider(height: 1),
          Padding(
            padding: EdgeInsets.symmetric(
              horizontal: side,
              vertical: DsSpace.lg,
            ),
            child: TabOrder.part(2, foot),
          ),
        ],
      ],
    );
    return TabOrder.group(column);
  }
}

/// The steps as a segmented line: the completed ones and the current one are
/// filled, a new one from its left end. The text «Крок 2 з 4» beside it says the
/// same, so a screen reader hears it only once.
class _StepsLine extends StatelessWidget {
  const _StepsLine({required this.step, required this.steps});

  final int step;
  final int steps;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return ExcludeSemantics(
      child: Row(
        spacing: DsSpace.xs,
        children: [
          for (var i = 1; i <= steps; i++)
            Expanded(
              child: ClipRRect(
                borderRadius: BorderRadius.circular(DsRadius.bar),
                child: ColoredBox(
                  color: scheme.outlineVariant,
                  child: SizedBox(
                    height: DsSpace.xs,
                    child: AnimatedFractionallySizedBox(
                      duration: DsMotion.of(context, DsDuration.entrance),
                      curve: DsMotion.standard,
                      alignment: AlignmentDirectional.centerStart,
                      widthFactor: i <= step ? 1 : 0,
                      child: ColoredBox(color: scheme.primary),
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}
