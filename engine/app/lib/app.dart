import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import 'core/l10n/app_localizations.dart';
import 'core/theme/app_theme.dart';
import 'core/ui/ds/ds.dart';
import 'core/ui/input_mode/input_mode.dart';
import 'core/ui/window_frame/window_frame.dart';
import 'features/bug_report/bug_report_scope.dart';
import 'features/program_updates/consent_page/consent_page.dart';
import 'features/program_updates/update_notice/update_notice.dart';
import 'shell/router.dart';

/// Root widget: the Material 3 theme that the user chose, the Ukrainian locale
/// and go_router. Above the navigator, so that they cover the login screen and
/// every dialog, are the input mode ([InputModeScope]: finger or mouse), the
/// screenshot boundary and Ctrl+Shift+B for a bug report ([BugReportScope]),
/// Esc for a snack bar ([SnackEscape], the last in line for the key), Esc for a
/// dialog or a list that a hint under the mouse does not swallow
/// ([TooltipEscape]), and, over every screen, the first-start consent of a
/// downloadable build ([ConsentGate]) and its new-version notice
/// ([UpdateNotice]). Around it all are the screen's safe area and the window
/// colour ([WindowFrame]).
class OblikApp extends ConsumerWidget {
  const OblikApp({super.key});

  static const locale = Locale('uk', 'UA');

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    return MaterialApp.router(
      title: 'chekchek',
      debugShowCheckedModeBanner: false,
      theme: ref.watch(appThemeProvider),
      locale: locale,
      supportedLocales: const [locale],
      localizationsDelegates: appLocalizationsDelegates,
      routerConfig: ref.watch(routerProvider),
      builder: (context, child) => WindowFrame(
        child: InputModeScope(
          child: BugReportScope(
            child: SnackEscape(
              child: TooltipEscape(
                // A build for download: the consent of the first start in front
                // of everything, the notice of a new version over it.
                child: ConsentGate(
                  // The notice is at the top but painted after the pages, so a
                  // page that blocks the semantics behind it (a modal route)
                  // does not hide the notice from a screen reader or from the
                  // test identifiers.
                  child: Column(
                    verticalDirection: VerticalDirection.up,
                    children: [
                      Expanded(child: child ?? const SizedBox.shrink()),
                      const UpdateNotice(),
                    ],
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
