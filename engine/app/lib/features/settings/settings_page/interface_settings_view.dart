import '../../../core/ui/ds/ds.dart';

import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/theme/theme_variant.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/theme_picker/theme_picker.dart';
import '../../../core/ui_prefs.dart';

/// «Адміністрування → Налаштування інтерфейсу»: the theme and the density of
/// tables of this computer; showing all sections and technical codes, messages about other users' changes, and side menu keys.
/// The values are stored in the database (`ui.prefs`) and in the browser.
class InterfaceSettingsView extends ConsumerWidget {
  const InterfaceSettingsView({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final prefs = ref.watch(interfacePrefsProvider);
    final notifier = ref.read(interfacePrefsProvider.notifier);
    final variant = ref.watch(themeVariantProvider);
    final density = ref.watch(tableDensityProvider);
    return ListView(
      padding: DsPage.body,
      children: [
        DsCard(
          child: Column(
            children: [
              // Lists every theme of the registry, with the description of the
              // chosen one below.
              Padding(
                padding: const EdgeInsets.all(DsSpace.xl),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Text('Тема оформлення', style: DsText.strong(context)),
                    const SizedBox(height: DsSpace.lg),
                    // The themes of the list in «⋮» of the top bar.
                    const ThemePicker.cards(key: Key('pref-theme')),
                    const SizedBox(height: DsSpace.lg),
                    Text(
                      '${variant.description} Тема запам\'ятовується на '
                      'цьому комп\'ютері.',
                      key: const Key('pref-theme-description'),
                      style: DsText.muted(context),
                    ),
                  ],
                ),
              ),
              const Divider(),
              Container(
                alignment: Alignment.centerLeft,
                padding: const EdgeInsets.all(DsSpace.xl),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text('Щільність таблиць', style: DsText.strong(context)),
                    const SizedBox(height: DsSpace.lg),
                    AppSegmented<DsDensity>(
                      key: const Key('pref-density'),
                      segments: [
                        for (final d in DsDensity.values)
                          AppSegment(d, d.label),
                      ],
                      selected: density,
                      onChanged: (v) => unawaited(
                        ref.read(tableDensityProvider.notifier).set(v),
                      ),
                    ),
                    const SizedBox(height: DsSpace.lg),
                    Text(
                      'У щільній таблиці видно більше рядків, у звичайній '
                      'їх легше читати. У низькому вікні (ноутбук) таблиці '
                      'документа щільні завжди, щоб під шапкою лишалося '
                      'досить рядків. Запам\'ятовується на цьому '
                      'комп\'ютері.',
                      style: DsText.muted(context),
                    ),
                  ],
                ),
              ),
              const Divider(),
              SwitchListTile(
                key: const Key('pref-show-all-sections'),
                value: prefs.showAllSections,
                onChanged: (v) => unawaited(notifier.setShowAllSections(v)),
                title: const Text('Показати всі розділи'),
                subtitle: const Text(
                  'Розділи, які організація не використовує (наприклад, '
                  '«ОЗ і НМА» для ФОП), показуються сірим з поясненням.',
                ),
              ),
              const Divider(),
              SwitchListTile(
                key: const Key('pref-show-tech-codes'),
                value: prefs.showTechCodes,
                onChanged: (v) => unawaited(notifier.setShowTechCodes(v)),
                title: const Text('Показувати технічні коди'),
                subtitle: const Text(
                  'Колонка «Код» у переліках звітів і довідників та коди '
                  'в довідці — для розробників і рецензентів.',
                ),
              ),
              const Divider(),
              SwitchListTile(
                key: const Key('pref-notify-others'),
                value: prefs.notifyOthers,
                onChanged: (v) => unawaited(notifier.setNotifyOthers(v)),
                title: const Text('Сповіщати про зміни інших користувачів'),
                subtitle: const Text(
                  'Коротке повідомлення внизу вікна, коли колега змінює '
                  'або проводить документ чи елемент довідника, '
                  'відкритий у вас, або документ вашого журналу.',
                ),
              ),
              const Divider(),
              // The main key of a document form keeps the form open, and the
              // other variant is an item of «Провести ▾». The text says
              // «стрілка», not «▾», because the font has no such glyph.
              SwitchListTile(
                key: const Key('pref-stay-after-post'),
                value: prefs.stayAfterPost,
                onChanged: (v) => unawaited(notifier.setStayAfterPost(v)),
                title: const Text('Після проведення лишатися в документі'),
                subtitle: Text(
                  AppCommands.byInput(
                    context,
                    keys:
                        '${AppCommands.hint(AppCommands.submit)} проводить '
                        'документ і лишає його відкритим, щоб перевірити '
                        'проводки, як «Провести» '
                        '(${AppCommands.hint(AppCommands.submitAndStay)}), — '
                        'так само й кнопка «Провести». «Провести і закрити» '
                        'тоді — у меню її стрілки.',
                    touch:
                        'Кнопка документа «Провести» проводить його й лишає '
                        'відкритим, щоб перевірити проводки. «Провести і '
                        'закрити» тоді — у меню її стрілки.',
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
