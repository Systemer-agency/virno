import 'package:material_ui/material_ui.dart';

import '../../core/models/server_enums.g.dart';
import '../../core/modules/slot.dart';
import '../../core/session.dart';
import '../../core/ui/ds/ds.dart';
import '../../shell/routes.dart';
import '../catalogs/catalog_extensions.dart';
import '../catalogs/catalog_slots.dart';
import '../setup/setup_logic.dart';
import '../setup/setup_slots.dart';
import 'diia_city_status_panel/diia_city_status_panel.dart';

/// What the client module `payroll` of `diia_city/` adds to the slots of the
/// generic screens (`diia_city_module.dart`).
final diiaCityContributions = <Contribution>[
  // The status of a Дія Сіті resident is a periodic record of the organization,
  // not a field; a ФОП cannot be a resident (ст. 5 Закону № 1667-IX).
  catalogCard.on(
    organizationCatalog,
    CatalogExtension(
      side: (ctx) => ctx.item.data['kind'] == OrgKind.fop.wire
          ? null
          : DiiaCityStatusPanel(
              key: ValueKey('diia-city:${ctx.item.id}'),
              org: ctx.item.id!,
            ),
      // The status in force and a few records: the fields of the card keep the
      // height (1280×700).
      sideMin: DsForm.statusPanelInSight,
    ),
  ),
  // The wizard has no step for a resident's people: once a resident is created,
  // the wizard's result says what to set up and takes the user there.
  setupPart.add(
    const SetupPart(SetupStep.summary, nextSteps: diiaCityNextSteps),
  ),
];

/// «Що налаштувати для Дія Сіті», shown after the wizard creates a resident
/// ([diiaCityResident]): the gig specialists with their gig contracts and the
/// ФОП contractors, whom the wizard does not enter (Закон № 1667-IX ст. 1
/// п. 12, ст. 18 — гіг-контракт; п. 177.8 ПКУ — ФОП підтверджує реєстрацію
/// витягом з ЄДР).
SetupTips? diiaCityNextSteps(SetupDraft d) => !diiaCityResident(d)
    ? null
    : (
        id: 'diia-city',
        title: 'Що налаштувати для Дія Сіті',
        tips: [
          (
            id: 'gig-specialists',
            label: 'Гіг-спеціалісти',
            text:
                'картка працівника з видом зайнятості «Гіг-спеціаліст '
                '(гіг-контракт, Дія Сіті)» (Кадри → Працівники)',
            location: AppRoutes.catalog('employee'),
          ),
          (
            id: 'gig-contracts',
            label: 'Гіг-контракти',
            text:
                'довідник «Договори ЦПД і гіг-контракти», вид «Гіг-контракт '
                '(резидент Дія Сіті)», виконавець — гіг-спеціаліст; '
                'винагороду нараховує «Акт виконаних робіт» з ПДФО 5 %',
            location: AppRoutes.catalog('payroll.gph_contract'),
          ),
          (
            id: 'fop-contractors',
            label: 'ФОП-підрядники',
            text:
                'контрагент виду «ФОП» з номером витягу з ЄДР у полі '
                '«Підтвердження державної реєстрації ФОП» (без нього з '
                'виплати ФОП утримують ПДФО і ВЗ, п. 177.8 ПКУ) і договір '
                'з ним (Адміністрування → Довідники → Контрагенти)',
            location: AppRoutes.catalog('counterparty'),
          ),
        ],
      );
