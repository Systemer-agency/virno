import 'package:go_router/go_router.dart';

import '../../core/ui/unload_guard.dart';

import 'package:material_ui/material_ui.dart';

import '../../core/ui/page_frame/page_frame.dart';
import '../../shell/routes.dart';
import 'numbering_page/numbering_page.dart';
import 'settings_page/norms_view/norm_card_page/norm_card_page.dart';
import 'settings_page/settings_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// `/settings?tab=general|accounting|norms|program|rates|interface|network`:
/// `&currency=<код>` is the currency «Курси валют» opens on, `&area=<GROUP>`
/// the area the «Норми законодавства» list is filtered by,
/// `&option=<module>.<option>` the «Облікова політика» option that gets focus,
/// `&module=<код>` the module «Налаштування програми» opens filtered by, and
/// `&setting=<код>` the setting it opens on.
///
/// `/settings/numbering?year=`: «Нумерація документів».
///
/// `/settings/norms/<код>?date=`: a norm card, a separate page with «←»
/// ([AppRoutes.norm]). Opened over the list, «←» goes back to that list with
/// its selection; opened directly (a link or a reload), to «Норми
/// законодавства». The former card address
/// `/settings?tab=norms&norm=<код>&date=` leads to its page.
final settingsRoutes = <RouteBase>[
  GoRoute(
    path: AppRoutes.settings,
    // A part that writes typed data asks (`UnsavedGuard`) before the page is
    // left through the side menu, Ctrl+K, Alt+digit, «←» or the browser.
    onExit: LeaveGuards.onExit,
    redirect: (context, state) {
      final q = state.uri.queryParameters;
      final norm = q['norm'];
      if (q['tab'] != SettingsTab.norms.name || norm == null) return null;
      return AppRoutes.norm(norm, date: q['date']);
    },
    pageBuilder: (context, state) {
      final tab = settingsTabOf(state.uri.queryParameters['tab']);
      // «Курси валют» of a currency (`&currency=EUR`, the card of a currency)
      final currency = state.uri.queryParameters['currency'];
      final normArea = state.uri.queryParameters['area'];
      // Opens «Облікова політика» on an option (`&option=payroll.retroDepth`, a
      // policy clause in an explanation card).
      final option = state.uri.queryParameters['option'];
      // «Налаштування програми» of a module (`&module=cash`, the item of a
      // section) or on a setting (`&setting=…`, the card of an explanation)
      final module = state.uri.queryParameters['module'];
      final setting = state.uri.queryParameters['setting'];
      return MenuPage(
        key: state.pageKey,
        child: SettingsPage(
          key: ValueKey((tab, currency, normArea, option, module, setting)),
          initialTab: tab,
          currency: currency,
          normArea: normArea,
          option: option,
          module: module,
          setting: setting,
        ),
      );
    },
  ),
  // «Нумерація документів»: `/settings/numbering?year=2026`
  GoRoute(
    path: NumberingPage.route,
    pageBuilder: (context, state) {
      final year = int.tryParse(state.uri.queryParameters['year'] ?? '');
      return MenuPage(
        key: state.pageKey,
        child: NumberingPage(key: ValueKey(year), year: year),
      );
    },
  ),
  // `/settings/norms` has no page, as the list of norms is a tab of
  // «Налаштування» (a card opened directly goes back there).
  PageBack.parentRoute(
    path: AppRoutes.normPages,
    to: (state) => AppRoutes.norms,
    routes: [
      GoRoute(
        path: ':code',
        builder: (context, state) {
          final code = state.pathParameters['code']!;
          final date = state.uri.queryParameters['date'];
          return NormCardPage(
            key: ValueKey('norm:$code:$date'),
            code: code,
            date: date,
          );
        },
      ),
    ],
  ),
];
