import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/ds/ds.dart';
import '../community_links_line/community_links_line.dart';
import '../updates_api.dart';

/// The first-start consent of a downloadable build: before «Перший запуск» it
/// shows a short notice and a checkbox, and the program goes no further until
/// it is ticked. The text has the number [consentVersion]; it is accepted once
/// per installation (`server.consent.set`) and asked again only for a text with
/// a higher number.
///
/// Space ticks the box (the focus starts on it), and Enter continues («Далі»),
/// from any focus on the screen ([ActionHost]), only when the box is ticked.
class ConsentPage extends ConsumerStatefulWidget {
  const ConsentPage({super.key});

  /// The heading of the card.
  static const title = 'Перш ніж почати';

  /// The first line: the program's current state.
  static const intro = 'virno активно розробляється.';

  /// Tells the user plainly that the version they run is one before 1.0.
  /// [version] is the program's, from `server.updateCheck.get`; it is empty
  /// with an older server that does not report it.
  static String versionLine(String version) => version.isEmpty
      ? 'Це версія до 1.0: до виходу версії 1.0 формат даних і можливості '
            'програми можуть змінюватися.'
      : 'Ви користуєтеся версією $version. До виходу версії 1.0 формат '
            'даних і можливості програми можуть змінюватися.';

  /// What this means for the user.
  static const points = [
    'Перевіряйте результати (проводки, звіти, декларації), перш ніж подавати '
        'звітність чи сплачувати податки.',
    'Робіть резервні копії баз і зберігайте їх окремо від програми.',
  ];

  /// What the program requests from the network (the server's
  /// `crate::update_check`); shown if the build checks for new versions.
  static const updatesText =
      'Раз на добу програма запитує в GitHub (репозиторій '
      'Systemer-agency/virno) лише номер останнього випуску, щоб повідомити '
      'вас про нову версію. Дані обліку нікуди не надсилаються. Вимкнути '
      'перевірку можна в «Про програму».';

  /// The tick.
  static const tickLabel =
      'Зрозуміло: це версія до 1.0, я перевіряю результати й роблю резервні '
      'копії';

  /// Why «Далі» waits.
  static const tickFirst = 'Спершу поставте позначку (Пробіл)';

  @override
  ConsumerState<ConsentPage> createState() => _ConsentPageState();
}

class _ConsentPageState extends ConsumerState<ConsentPage> {
  bool _ticked = false;

  /// The checkbox: keyboard focus starts on it, so Space works immediately.
  /// Focus is also requested after the first frame, because in the browser the
  /// page may appear before the window has keyboard focus, and `autofocus`
  /// alone gets lost there.
  final _tick = FocusNode(debugLabel: 'consent-tick');

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && !_ticked) _tick.requestFocus();
    });
  }

  @override
  void dispose() {
    _tick.dispose();
    super.dispose();
  }

  /// The card width, equal to the login form's.
  static const _width = 560.0;

  Future<String?> _accept() async {
    await ref.read(programUpdatesApiProvider).acceptConsent(consentVersion);
    if (!mounted) return null;
    // A hint of «Далі» pressed before the tick does not follow to the program.
    ScaffoldMessenger.maybeOf(context)?.hideCurrentSnackBar();
    // The gate reads it again and lets the program through.
    ref.invalidate(consentStateProvider);
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final check = ref.watch(updateCheckProvider).value;
    final updates = check?.configured ?? true;
    return Scaffold(
      key: const Key('consent-page'),
      body: ColoredBox(
        color: DsColors.of(context).page,
        child: Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(DsSpace.xxl),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: _width),
              child: TitledCard(
                title: ConsentPage.title,
                mark: const BrandLogo(
                  key: Key('consent-logo'),
                  height: 48,
                  writes: true,
                ),
                child: ActionHost(
                  actions: [
                    AppAction(
                      id: 'consent-next',
                      label: 'Далі',
                      shortcut: const SingleActivator(LogicalKeyboardKey.enter),
                      primary: true,
                      enabled: _ticked,
                      disabledReason: ConsentPage.tickFirst,
                      run: _accept,
                    ),
                  ],
                  // Keyboard order is checkbox → «Далі» → links. The checkbox
                  // is the first stop, so it gets focus regardless of what
                  // assigns the first stop (the browser gives a new page the
                  // first stop of its order).
                  child: FocusTraversalGroup(
                    policy: OrderedTraversalPolicy(),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        // The card's title is its logo, so the heading goes
                        // here.
                        Text(
                          ConsentPage.title,
                          key: const Key('consent-title'),
                          style: Theme.of(context).textTheme.headlineSmall,
                        ),
                        const SizedBox(height: DsSpace.md),
                        Text(
                          ConsentPage.intro,
                          key: const Key('consent-intro'),
                          style: DsText.strong(context),
                        ),
                        const SizedBox(height: DsSpace.sm),
                        Text(
                          ConsentPage.versionLine(check?.currentVersion ?? ''),
                          key: const Key('consent-version'),
                        ),
                        const SizedBox(height: DsSpace.sm),
                        for (final point in ConsentPage.points)
                          Padding(
                            padding: const EdgeInsets.only(bottom: DsSpace.xs),
                            child: Text('•  $point'),
                          ),
                        if (updates) ...[
                          const SizedBox(height: DsSpace.md),
                          const Text(
                            ConsentPage.updatesText,
                            key: Key('consent-updates'),
                          ),
                        ],
                        const SizedBox(height: DsSpace.sm),
                        const FocusTraversalOrder(
                          order: NumericFocusOrder(3),
                          child: CommunityLinksLine(),
                        ),
                        const SizedBox(height: DsSpace.lg),
                        FocusTraversalOrder(
                          order: const NumericFocusOrder(1),
                          child: CheckboxListTile(
                            key: const Key('consent-tick'),
                            value: _ticked,
                            focusNode: _tick,
                            autofocus: true,
                            contentPadding: EdgeInsets.zero,
                            controlAffinity: ListTileControlAffinity.leading,
                            title: const Text(ConsentPage.tickLabel),
                            onChanged: (v) =>
                                setState(() => _ticked = v ?? false),
                          ),
                        ),
                        const SizedBox(height: DsSpace.lg),
                        const FocusTraversalOrder(
                          order: NumericFocusOrder(2),
                          child: Align(
                            alignment: AlignmentDirectional.centerEnd,
                            child: ActionButtons(),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Stands in front of the whole program ([child]: the login, «Перший запуск»,
/// the shell) while the user at this computer has not accepted the text of
/// [consentVersion] ([ConsentState.pending]). Until the server answers, it
/// shows only the page color, not the screen behind it, so «Перший запуск» does
/// not flash before the notice. Any other build, an older server or a failed
/// call goes straight to [child].
///
/// It sits above the navigator (`OblikApp.builder`), so the page brings its own
/// overlay for the hints of its buttons.
class ConsentGate extends ConsumerWidget {
  const ConsentGate({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final consent = ref.watch(consentStateProvider);
    if (consent.isLoading && !consent.hasValue) {
      return ColoredBox(
        key: const Key('consent-waiting'),
        color: DsColors.of(context).page,
      );
    }
    if (consent.value?.pending ?? false) {
      return Overlay(
        initialEntries: [OverlayEntry(builder: (_) => const ConsentPage())],
      );
    }
    return child;
  }
}
