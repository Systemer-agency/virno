import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/ds/ds.dart';
import '../bases_api.dart';

/// One of the two paths of «З чого почнемо?»: a large card that works as a
/// button. A click, Enter or Space moves on immediately, with nothing to
/// confirm after the choice. The frame shows the focus.
class FirstRunPathCard extends StatefulWidget {
  const FirstRunPathCard({
    super.key,
    required this.semanticsId,
    required this.icon,
    required this.purpose,
    required this.title,
    required this.text,
    required this.onPressed,
    this.focusNode,
  });

  /// `action:<id>`.
  final String semanticsId;
  final IconData icon;

  /// What the way is for: «Для знайомства», «Для роботи».
  final String purpose;
  final String title;
  final String text;

  /// `null` if the path is closed (the notice of the step says why).
  final VoidCallback? onPressed;
  final FocusNode? focusNode;

  @override
  State<FirstRunPathCard> createState() => _FirstRunPathCardState();
}

class _FirstRunPathCardState extends State<FirstRunPathCard> {
  bool _focused = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final enabled = widget.onPressed != null;
    final radius = BorderRadius.circular(DsShape.of(context).radiusCard);
    return withSemanticsId(
      widget.semanticsId,
      Semantics(
        button: true,
        enabled: enabled,
        child: Material(
          color: scheme.surface,
          shape: RoundedRectangleBorder(
            borderRadius: radius,
            side: BorderSide(
              color: _focused ? scheme.primary : scheme.outlineVariant,
              width: _focused ? DsWorkspace.focusRing : 1,
            ),
          ),
          child: InkWell(
            focusNode: widget.focusNode,
            borderRadius: radius,
            overlayColor: DsHover.overlay(scheme.primary),
            onFocusChange: (f) => setState(() => _focused = f),
            onTap: widget.onPressed,
            child: Padding(
              padding: const EdgeInsets.all(DsSpace.xl),
              child: Row(
                children: [
                  Icon(widget.icon, size: DsSize.iconXl, color: scheme.primary),
                  const SizedBox(width: DsSpace.xl),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          widget.purpose,
                          style: DsText.captionMuted(context),
                        ),
                        const SizedBox(height: DsSpace.xxs),
                        Text(widget.title, style: DsText.headline(context)),
                        const SizedBox(height: DsSpace.sm),
                        Text(widget.text),
                      ],
                    ),
                  ),
                  const SizedBox(width: DsSpace.lg),
                  Icon(
                    Icons.arrow_forward,
                    size: DsSize.iconLg,
                    color: scheme.primary,
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The ready-made companies of the program (`infobase.template.list`), each a
/// card with two short lines: what it does, with its taxation, and whose work
/// it resembles. It is one choice and one Tab stop: ↑ / ↓ choose, Enter moves
/// to the next step. A template that cannot be taken is shown inactive with its
/// reason.
class FirstRunCompanies extends StatelessWidget {
  const FirstRunCompanies({
    super.key,
    required this.templates,
    required this.chosen,
    required this.onChanged,
    required this.onSubmit,
    required this.focusOf,
  });

  final List<DemoTemplate> templates;
  final String? chosen;
  final ValueChanged<DemoTemplate> onChanged;

  /// Enter on a company: it is already chosen, so the key moves on.
  final VoidCallback onSubmit;

  /// The focus node of a company's radio button, looked up by its code.
  final FocusNode Function(String code) focusOf;

  /// The keyboard follows the choice: a click that left it on another company
  /// would show two of them framed, and Enter would seem to take the other one.
  void _choose(DemoTemplate t) {
    focusOf(t.code).requestFocus();
    onChanged(t);
  }

  @override
  Widget build(BuildContext context) => RadioGroup<String>(
    groupValue: chosen,
    onChanged: (code) {
      final t = templates.where((t) => t.code == code).firstOrNull;
      if (t != null && t.available) _choose(t);
    },
    child: CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.enter): onSubmit,
        const SingleActivator(LogicalKeyboardKey.numpadEnter): onSubmit,
      },
      child: Column(
        key: const Key('first-run-companies'),
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: DsSpace.sm,
        children: [
          for (final t in templates)
            _CompanyCard(
              template: t,
              selected: t.code == chosen,
              focusNode: focusOf(t.code),
              onTap: t.available ? () => _choose(t) : null,
            ),
        ],
      ),
    ),
  );
}

class _CompanyCard extends StatefulWidget {
  const _CompanyCard({
    required this.template,
    required this.selected,
    required this.onTap,
    required this.focusNode,
  });

  final DemoTemplate template;
  final bool selected;

  /// `null`: the template is not available.
  final VoidCallback? onTap;
  final FocusNode focusNode;

  @override
  State<_CompanyCard> createState() => _CompanyCardState();
}

class _CompanyCardState extends State<_CompanyCard> {
  bool _focused = false;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final t = widget.template;
    final card = t.card;
    final enabled = widget.onTap != null;
    final reason = enabled ? null : t.reason ?? 'Буде в наступній версії';
    final muted = DsText.captionMuted(context);
    final radius = BorderRadius.circular(DsShape.of(context).radiusControl);
    return Semantics(
      identifier: optionIdOf(t.code),
      container: true,
      selected: widget.selected,
      enabled: enabled,
      child: Material(
        color: widget.selected ? scheme.secondaryContainer : scheme.surface,
        shape: RoundedRectangleBorder(
          borderRadius: radius,
          side: BorderSide(
            color: widget.selected || _focused
                ? scheme.primary
                : scheme.outlineVariant,
            width: _focused ? DsWorkspace.focusRing : 1,
          ),
        ),
        child: InkWell(
          key: Key('first-run-company-${t.code}'),
          borderRadius: radius,
          // The radio button is the stop of the keyboard, not the card.
          canRequestFocus: false,
          onTap: widget.onTap,
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: DsSpace.lg,
              vertical: DsSpace.sm,
            ),
            child: Row(
              children: [
                SizedBox.square(
                  dimension: DsSize.iconLg,
                  child: Focus(
                    canRequestFocus: false,
                    skipTraversal: true,
                    onFocusChange: (f) => setState(() => _focused = f),
                    child: Radio<String>(
                      value: t.code,
                      focusNode: widget.focusNode,
                      enabled: enabled,
                      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                      visualDensity: const VisualDensity(
                        horizontal: VisualDensity.minimumDensity,
                        vertical: VisualDensity.minimumDensity,
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: DsSpace.lg),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text.rich(
                        TextSpan(
                          children: [
                            TextSpan(
                              text: card?.business ?? t.label,
                              style: DsText.strong(context),
                            ),
                            if (card != null)
                              TextSpan(text: '  ·  ${card.taxation}'),
                          ],
                        ),
                      ),
                      Text(
                        reason ?? card?.suits ?? t.description,
                        style: reason == null
                            ? muted
                            : DsText.caption(context)
                                  .copyWith(color: scheme.tertiary),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
