import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../core/format/period.dart';
import '../../core/modules/active_modules.dart';
import '../../core/providers.dart';
import '../../core/session.dart';
import '../../core/ui/async_view/async_view.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/error_view/error_view.dart';
import '../../core/ui/page_frame/page_frame.dart';
import '../../features/sections/section_slots.dart';
import '../../features/sections/sections_provider.dart';
import '../client_screens.dart';
import '../routes.dart';
import '../target_opener.dart';
import '../target_place.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// What a `/open?t=…` link resolves to ([targetPlanProvider]).
sealed class TargetPlan {
  const TargetPlan();
}

/// Go to [location]; [allowed] is the server's verdict.
final class TargetGo extends TargetPlan {
  const TargetGo(this.location, this.allowed);

  final String location;
  final TargetAllowed allowed;
}

/// The target does not open; [reason] is shown to the user.
final class TargetStop extends TargetPlan {
  const TargetStop(this.reason);

  final String reason;
}

/// The plan for a link whose `t` is the parameter: parses the target
/// ([Target.fromParam]), gets the server's verdict for the signed-in user in
/// the menu of the organization they work in (`ui.target.resolve`) and finds
/// the screen ([targetPlace]). If the server fails to answer, the provider ends
/// in an error («Повторити»).
final targetPlanProvider = FutureProvider.autoDispose
    .family<TargetPlan, String?>((ref, param) async {
      final Target target;
      try {
        target = Target.fromParam(param ?? '');
      } on TargetError catch (e) {
        return TargetStop(e.message);
      }
      // The organizations may still be loading right after the start.
      String? org;
      try {
        org = (await ref.read(activeOrganizationFutureProvider))?.id;
      } on Object {
        org = ref.read(activeOrgIdProvider);
      }
      final rpc = ref.read(rpcProvider);
      final verdict = await checkTarget(rpc, target, org: org);
      final TargetAllowed allowed;
      switch (verdict) {
        case TargetDenied(:final reason):
          return TargetStop(reason);
        case final TargetAllowed a:
          allowed = a;
      }
      final modules = ref.read(activeModulesProvider);
      final screens = ref.read(clientScreensProvider);
      // Only a processor needs the menu of all sections: the menu says which
      // route, module page or form it has.
      final place = target is ProcessorTarget
          ? targetPlace(
              target,
              sections: parseSections(
                await rpc.call('meta.sections', {'org': ?org, 'all': true}),
              ),
              screens: screens,
              moduleScreen: (code, period) => processorScreenOf(
                modules,
                code,
              )?.location(period: Period.tryParse(period)),
            )
          : targetPlace(target, screens: screens);
      return switch (place) {
        TargetRoute(:final location) => TargetGo(location, allowed),
        TargetNowhere(:final reason) => TargetStop(reason),
      };
    });

/// `/open?t=<ціль>`: the screen that a link names as data (a [Target] of the
/// API; `t` is [Target.toParam]). The page goes to the same screen that the
/// menu opens ([targetPlanProvider]) and replaces its own address with the
/// address of that screen, so «Назад» and a reload behave as on that screen. If
/// the client cannot read the target, this version does not know its kind, the
/// target does not exist or the user may not open it, the page says why; it is
/// never blank.
///
/// It is inside the shell: without a session the login comes first and then
/// brings the user back here ([AuthGate]).
class OpenTargetPage extends ConsumerStatefulWidget {
  const OpenTargetPage({super.key, required this.param, this.request});

  /// The `t` parameter of the address; `null` if there is none.
  final String? param;

  /// The [TargetOpener.open] caller waiting for the outcome; `null` if the link
  /// was typed or followed.
  final OpenTargetRequest? request;

  @override
  ConsumerState<OpenTargetPage> createState() => _OpenTargetPageState();
}

class _OpenTargetPageState extends ConsumerState<OpenTargetPage> {
  /// The page went on to the screen (once).
  bool _gone = false;

  void _follow(AsyncValue<TargetPlan>? _, AsyncValue<TargetPlan> next) {
    // The server did not answer: the page offers «Повторити», the caller
    // hears the failure.
    if (next case AsyncError(:final error)) {
      widget.request?.complete(TargetRefused(describeError(error)));
      return;
    }
    switch (next.value) {
      case TargetStop(:final reason):
        widget.request?.complete(TargetRefused(reason));
      case final TargetGo go when !_gone:
        _gone = true;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) _go(go);
        });
      case _:
    }
  }

  void _go(TargetGo go) {
    final host = SnackHost.of(context);
    final router = GoRouter.of(context);
    widget.request?.complete(
      TargetOpened(go.location, label: go.allowed.label),
    );
    // The address of the screen replaces `/open?t=…` in the history of the
    // browser too: «Назад» does not come back here to be sent on again.
    Router.neglect(context, () {
      if (widget.request != null) {
        // Opened over a page ([TargetOpener.open]): «←» goes back to it.
        unawaited(router.replace<void>(go.location));
      } else {
        router.go(go.location);
      }
    });
    if (!go.allowed.shown) {
      final hint = go.allowed.hiddenHint;
      host?.show(
        'Цього пункту немає в меню організації${hint == null ? '' : ': $hint'}',
      );
    }
  }

  @override
  void initState() {
    super.initState();
    ref.listenManual(
      targetPlanProvider(widget.param),
      _follow,
      fireImmediately: true,
    );
  }

  @override
  Widget build(BuildContext context) {
    final provider = targetPlanProvider(widget.param);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): () =>
            context.go(AppRoutes.dashboard),
      },
      child: PageFrame(
        title: 'Посилання на екран',
        child: AsyncView<TargetPlan>(
          value: ref.watch(provider),
          onRetry: () => ref.invalidate(provider),
          data: (plan) => switch (plan) {
            TargetStop(:final reason) => EmptyState(
              key: const Key('open-target-refusal'),
              icon: DsIcons.linkOff,
              message: reason,
              action: FilledButton(
                key: const Key('open-target-home'),
                autofocus: true,
                onPressed: () => context.go(AppRoutes.dashboard),
                child: const Text('На головну'),
              ),
            ),
            TargetGo() => const LoadingIndicator(label: 'Відкриття екрана…'),
          },
        ),
      ),
    );
  }
}

/// `/open?t=…` ([OpenTargetPage]).
final openTargetRoutes = <RouteBase>[
  GoRoute(
    path: openTargetPath,
    pageBuilder: (context, state) => MenuPage(
      key: state.pageKey,
      child: OpenTargetPage(
        key: ValueKey('open:${state.uri.query}'),
        param: state.uri.queryParameters['t'],
        request: switch (state.extra) {
          final OpenTargetRequest r => r,
          _ => null,
        },
      ),
    ),
  ),
];
