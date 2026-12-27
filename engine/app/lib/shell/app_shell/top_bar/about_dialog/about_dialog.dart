/// «Про програму»: the program version and build, its data format and the page
/// where new versions are published. A downloadable build checks for new
/// versions itself (on the server, `server.updateCheck.get`): the dialog says
/// whether a newer version is out (with a link to its page), that this one is
/// the latest, or that the check failed. It also holds the on/off switch of the
/// check. Other builds do not check: the user opens «Нові версії» (if the build
/// names the page) and downloads manually. At the end: whose the program is, its
/// licence and its source.
library;

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../core/community_links.dart';
import '../../../../core/diagnostics/client_diagnostics.dart';
import '../../../../core/models/meta.dart';
import '../../../../core/providers.dart';
import '../../../../features/bases/bases_api.dart';
import '../../../../features/program_updates/updates_api.dart';
import '../../../../core/ui/app_dialog/app_dialog.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/error_view/error_view.dart';
import '../../../../core/ui/url_opener.dart';
import '../../../routes.dart';

/// The build of this client (`--dart-define=OBLIK_BUILD=…`, empty in
/// development); tests override it.
final clientBuildProvider = Provider<String>((ref) => clientBuild);

/// What the program reports about itself: the version from `system.info.get`
/// and the builds of the server and of this client.
class ProgramVersion {
  const ProgramVersion({this.info, this.clientBuild = ''});

  final SystemInfo? info;

  /// `git describe` of the client build; empty in development.
  final String clientBuild;

  /// `0.3.1`; empty while `system.info.get` has not answered.
  String get version => info?.version ?? '';

  /// «virno 0.3.1».
  String get title => version.isEmpty ? 'virno' : 'virno $version';

  /// The build of the server as it came (`v0.3.1-2-gabc 2026-11-07`).
  String get build => info?.build ?? '';

  /// `v0.3.1-2-gabc` of [build].
  String get buildId {
    final (id, _) = _splitBuild(build);
    return id;
  }

  /// «v0.3.1-2-gabc від 07.11.2026»; empty without a build.
  String get buildLabel {
    final (id, date) = _splitBuild(build);
    if (id.isEmpty) return '';
    return date == null ? id : '$id від $date';
  }

  /// The client was built from another commit than the server answering
  /// it: a separate web build or a desktop client on another server.
  bool get clientDiffers =>
      clientBuild.isNotEmpty && buildId.isNotEmpty && clientBuild != buildId;

  /// The new-versions page that the server names for its build
  /// (`system.info.releasesUrl`); `null` if there is none: the open build has
  /// no such page, and the dialog shows no link.
  String? get releasesUrl => switch (info?.releasesUrl) {
    final url? when url.isNotEmpty => url,
    _ => null,
  };

  /// What «Копіювати» puts on the clipboard: a line for a bug report.
  String get copyText => [
    [title, if (build.isNotEmpty) 'збірка $build'].join(', '),
    if (clientDiffers) 'Збірка клієнта: $clientBuild',
    if (info?.formatEpoch case final epoch?) 'Формат даних: $epoch',
  ].join('\n');

  /// `<id> <YYYY-MM-DD>` → the id and the date as «DD.MM.YYYY».
  static (String, String?) _splitBuild(String build) {
    final b = build.trim();
    final match = RegExp(r'^(.*\S)\s+(\d{4})-(\d{2})-(\d{2})$').firstMatch(b);
    if (match == null) return (b, null);
    return (match[1]!, '${match[4]}.${match[3]}.${match[2]}');
  }
}

/// The [ProgramVersion] of the server that is currently answering.
final programVersionProvider = Provider<ProgramVersion>(
  (ref) => ProgramVersion(
    info: ref.watch(systemInfoProvider).value,
    clientBuild: ref.watch(clientBuildProvider),
  ),
);

/// The first line of the menu `⋮`: «virno 0.3.1» and its build under it.
/// Not an item: it only shows the version.
class ProgramVersionLine extends ConsumerWidget {
  const ProgramVersionLine({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final v = ref.watch(programVersionProvider);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(v.title, style: DsText.strong(context)),
        if (v.buildLabel.isNotEmpty)
          Text('Збірка ${v.buildLabel}', style: DsText.captionMuted(context)),
      ],
    );
  }
}

/// Opens «Про програму».
Future<void> showAboutProgramDialog(BuildContext context) =>
    showAppDialog<void>(context, builder: (_) => const AboutProgramDialog());

/// «Про програму» (`AppDialog`, small): the version, build, data format and
/// database; «Нові версії» opens the releases page, «Копіювати» copies the
/// version and build to the clipboard.
class AboutProgramDialog extends ConsumerWidget {
  const AboutProgramDialog({super.key});

  Future<void> _openLink(
    BuildContext context,
    WidgetRef ref,
    String url,
  ) async {
    final ok = await ref.read(urlOpenerProvider)(url);
    if (!ok && context.mounted) {
      showErrorSnack(
        context,
        UserError('Не вдалося відкрити посилання $url. Скопіюйте його вручну.'),
      );
    }
  }

  Future<void> _copy(BuildContext context, String text) async {
    await Clipboard.setData(ClipboardData(text: text));
    if (context.mounted) {
      showInfoSnack(context, 'Версію і збірку скопійовано');
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final v = ref.watch(programVersionProvider);
    final info = v.info;
    final base = ref.watch(currentBaseNameProvider);
    final updates =
        ref.watch(updateCheckProvider).value ?? UpdateCheck.unavailable;
    return AppDialog(
      key: const Key('about-dialog'),
      title: 'Про програму',
      size: DialogSize.small,
      dismiss: DialogDismiss.close,
      headerActions: [
        ToolbarIconButton(
          key: const Key('about-copy'),
          tooltip: 'Копіювати версію і збірку',
          icon: DsIcons.copy,
          onPressed: () => unawaited(_copy(context, v.copyText)),
        ),
      ],
      actions: [
        TextButton(
          key: const Key('about-help'),
          onPressed: () {
            Navigator.of(context).pop();
            context.go(AppRoutes.helpRoot);
          },
          child: const Text('Можливості програми'),
        ),
      ],
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          // The logo of the program heads «Про програму».
          const BrandWordmark(
            key: Key('about-logo'),
            label: BrandLogo.name,
            height: 44,
            writes: true,
          ),
          const SizedBox(height: DsSpace.lg),
          const Text(
            'virno — тестова версія української облікової програми. '
            'Дані зберігаються лише на цьому комп\'ютері.',
          ),
          const SizedBox(height: DsSpace.lg),
          KeyValueList(
            key: const Key('about-facts'),
            items: [
              KeyValue(
                'Версія',
                v.title,
                key: const Key('about-version'),
                emphasis: true,
              ),
              if (v.buildLabel.isNotEmpty)
                KeyValue(
                  v.clientDiffers ? 'Збірка сервера' : 'Збірка',
                  v.buildLabel,
                  key: const Key('about-build'),
                ),
              if (v.clientDiffers)
                KeyValue(
                  'Збірка клієнта',
                  v.clientBuild,
                  key: const Key('about-client-build'),
                ),
              if (info?.formatEpoch case final epoch?)
                KeyValue('Формат даних', '$epoch'),
              if (info?.schemaVersion case final schema?)
                KeyValue('Версія схеми бази', schema),
              if (base != null) KeyValue('База', base),
              if (info?.dataDirRelativePath case final file?)
                KeyValue('Файл бази', file),
            ],
          ),
          if (v.clientDiffers) ...[
            const SizedBox(height: DsSpace.md),
            Text(
              'Клієнт і сервер — з різних збірок.',
              style: DsText.captionMuted(context),
            ),
          ],
          if (updates.configured) ...[
            const SizedBox(height: DsSpace.lg),
            const ProgramUpdatesSection(),
          ] else if (v.releasesUrl case final releases?) ...[
            const SizedBox(height: DsSpace.lg),
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: TextButton.icon(
                key: const Key('about-releases'),
                onPressed: () => unawaited(_openLink(context, ref, releases)),
                icon: const Icon(DsIcons.open),
                label: const Text('Нові версії'),
              ),
            ),
            Text(
              'Програма не перевіряє оновлення сама. Нові версії публікуються '
              'на сторінці випусків: $releases',
              style: DsText.captionMuted(context),
            ),
          ],
          if (info != null && info.modules.isNotEmpty) ...[
            const SizedBox(height: DsSpace.lg),
            Text('Модулі: ${info.modules.map((m) => m.label).join(', ')}'),
          ],
          // The legal notices of the program (AGPL-3.0, section 5d), and its
          // source for every user, also over the network (section 13): any
          // build has them.
          const SizedBox(height: DsSpace.lg),
          Text(
            programRightsText,
            key: const Key('about-rights'),
            style: DsText.captionMuted(context),
          ),
          const SizedBox(height: DsSpace.xs),
          Wrap(
            spacing: DsSpace.sm,
            children: [
              TextButton.icon(
                key: const Key('about-source'),
                onPressed: () =>
                    unawaited(_openLink(context, ref, sourceCodeUrl)),
                icon: const Icon(DsIcons.open),
                label: const Text('Код програми'),
              ),
              TextButton.icon(
                key: const Key('about-license'),
                onPressed: () => unawaited(_openLink(context, ref, licenseUrl)),
                icon: const Icon(DsIcons.open),
                label: const Text('Текст ліцензії'),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

/// The «Нові версії» section of «Про програму» in a downloadable build: what
/// the server's check found, the download link for a newer version and the on/off
/// switch of the check (only for a user at the computer that runs the program).
class ProgramUpdatesSection extends ConsumerWidget {
  const ProgramUpdatesSection({super.key});

  /// The status line for [check].
  static String statusText(UpdateCheck check) => switch (check.status) {
    UpdateStatus.newer => 'Доступна нова версія ${check.latest?.version}',
    UpdateStatus.latest => 'У вас остання версія',
    UpdateStatus.failed => 'Не вдалося перевірити нові версії',
    UpdateStatus.waiting => 'Перевіряємо нові версії…',
    UpdateStatus.off => 'Перевірку нових версій вимкнено',
    UpdateStatus.unavailable => 'Ця збірка не перевіряє нових версій',
  };

  static const switchLabel =
      'Перевіряти нові версії (раз на добу запитувати в GitHub номер '
      'останнього випуску)';

  Future<void> _open(BuildContext context, WidgetRef ref, String url) async {
    final ok = await ref.read(urlOpenerProvider)(url);
    if (!ok && context.mounted) {
      showErrorSnack(
        context,
        UserError('Не вдалося відкрити посилання $url. Скопіюйте його вручну.'),
      );
    }
  }

  Future<void> _switch(BuildContext context, WidgetRef ref, bool on) async {
    try {
      await ref.read(programUpdatesApiProvider).setEnabled(on);
    } on Object catch (e) {
      if (context.mounted) showErrorSnack(context, e);
    }
    if (context.mounted) ref.invalidate(updateCheckProvider);
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final check =
        ref.watch(updateCheckProvider).value ?? UpdateCheck.unavailable;
    final newer = check.newer;
    final on = check.status != UpdateStatus.off;
    return Column(
      key: const Key('about-updates'),
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(
          statusText(check),
          key: const Key('about-update-status'),
          style: newer == null ? null : DsText.strong(context),
        ),
        if (newer != null)
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: withSemanticsId(
              'action:about-update-download',
              TextButton.icon(
                key: const Key('about-update-download'),
                onPressed: () => unawaited(_open(context, ref, newer.url)),
                icon: const Icon(DsIcons.download),
                label: Text('Що нового й завантажити ${newer.version}'),
              ),
            ),
          ),
        CheckboxListTile(
          key: const Key('about-update-switch'),
          value: on,
          dense: true,
          contentPadding: EdgeInsets.zero,
          controlAffinity: ListTileControlAffinity.leading,
          title: const Text(switchLabel),
          subtitle: check.mayChange
              ? null
              : const Text(
                  'Змінити можна лише на комп\'ютері, де запущено програму',
                ),
          onChanged: check.mayChange
              ? (v) => unawaited(_switch(context, ref, v ?? false))
              : null,
        ),
      ],
    );
  }
}
