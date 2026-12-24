# Контраст тем інтерфейсу

> Згенеровано тестом `engine/app/test/core/theme/theme_contrast_test.dart` (`THEMES_UPDATE=1 flutter test test/core/theme/theme_contrast_test.dart`); не правити руками.

Пороги WCAG 2.2 AA: текст — 4,5 : 1 (SC 1.4.3), рамки полів, рамка фокуса, значки й смуги — 3 : 1 (SC 1.4.11). Великого тексту в клієнті немає. Колір, що лежить на іншому з прозорістю, спершу накладено на тло. Пару нижче порога тест не пропускає.

| Пара (колір / тло) | Поріг | virno | Скарбниця | Вечірня | Каламар |
|---|---|---|---|---|---|
| onSurface / surface | 4,50 | 16,66 | 17,29 | 14,46 | 14,82 |
| onSurface / page | 4,50 | 15,59 | 15,26 | 15,75 | 13,83 |
| onSurface / gridStripe | 4,50 | 16,03 | 16,11 | 13,84 | 13,96 |
| onSurface / gridHeader | 4,50 | 15,28 | 13,79 | 12,57 | 12,54 |
| onSurface / surfaceContainerHighest | 4,50 | 13,62 | 12,51 | 10,08 | 11,32 |
| onSurfaceVariant / surface | 4,50 | 6,31 | 7,67 | 8,59 | 7,82 |
| onSurfaceVariant / page | 4,50 | 5,90 | 6,77 | 9,35 | 7,30 |
| onSurfaceVariant / gridStripe | 4,50 | 6,07 | 7,14 | 8,22 | 7,37 |
| onSurfaceVariant / gridHeader | 4,50 | 5,79 | 6,11 | 7,47 | 6,62 |
| onSurface / selection (primaryContainer) | 4,50 | 13,90 | 13,72 | 8,09 | 12,04 |
| fieldHint (підказка в полі) / surface | 4,50 | 5,03 | 5,72 | 6,34 | 6,22 |
| gridHeaderText / gridHeader | 4,50 | 8,92 | 11,09 | 9,70 | 10,78 |
| onPrimary / primary (кнопка) | 4,50 | 8,19 | 8,31 | 9,95 | 9,58 |
| primary / surface (посилання) | 4,50 | 8,19 | 8,31 | 10,32 | 9,18 |
| grandTotal («Всього») / surface | 4,50 | 8,19 | 8,31 | 10,32 | 9,18 |
| onPrimaryContainer / primaryContainer | 4,50 | 12,06 | 11,43 | 7,30 | 11,16 |
| onSecondaryContainer / secondaryContainer (рядок підсумку) | 4,50 | 11,60 | 13,98 | 9,32 | 12,09 |
| onTertiaryContainer / tertiaryContainer | 4,50 | 10,16 | 9,95 | 9,91 | 12,33 |
| onTertiary / tertiary (знайдене пошуком у вибраному рядку) | 4,50 | 6,85 | 6,51 | 8,76 | 8,58 |
| error / surface (від'ємне, помилка поля) | 4,50 | 6,54 | 6,54 | 8,51 | 7,06 |
| error / gridStripe | 4,50 | 6,29 | 6,09 | 8,14 | 6,65 |
| onErrorContainer / errorContainer | 4,50 | 10,96 | 10,66 | 10,57 | 10,50 |
| success / surface (проведено) | 4,50 | 5,84 | 5,74 | 10,06 | 6,67 |
| success / gridStripe | 4,50 | 5,62 | 5,35 | 9,62 | 6,28 |
| onSuccessContainer / successContainer | 4,50 | 10,63 | 10,41 | 9,86 | 9,98 |
| warning / surface (увага) | 4,50 | 5,93 | 5,69 | 9,34 | 5,90 |
| warning / gridStripe | 4,50 | 5,70 | 5,30 | 8,93 | 5,56 |
| onWarningContainer / warningContainer | 4,50 | 10,94 | 10,84 | 9,66 | 9,84 |
| tertiary / surface (очікує) | 4,50 | 6,85 | 6,51 | 8,89 | 8,22 |
| debit / surface | 4,50 | 6,96 | 7,70 | 9,31 | 8,38 |
| credit / surface | 4,50 | 6,79 | 7,73 | 9,67 | 7,46 |
| debit / gridStripe | 4,50 | 6,70 | 7,17 | 8,91 | 7,89 |
| credit / gridStripe | 4,50 | 6,54 | 7,21 | 9,26 | 7,03 |
| debit / selection | 4,50 | 5,81 | 6,11 | 5,21 | 6,81 |
| credit / selection | 4,50 | 5,67 | 6,14 | 5,41 | 6,07 |
| deletedRowText / surface | 4,50 | 5,03 | 5,56 | 6,34 | 5,47 |
| deletedRowText / gridStripe | 4,50 | 4,84 | 5,19 | 6,07 | 5,15 |
| onInverseSurface / inverseSurface (снекбар) | 4,50 | 11,70 | 13,76 | 14,46 | 12,55 |
| onTooltip / tooltip | 4,50 | 15,15 | 13,76 | 14,46 | 12,55 |
| onAiMark / aiMark (позначка ШІ) | 4,50 | 6,58 | 8,24 | 9,52 | 7,24 |
| navForeground / navBackground | 4,50 | 8,52 | 10,29 | 12,19 | 10,21 |
| navBrand / navBackground | 4,50 | 10,94 | 15,56 | 16,81 | 7,35 |
| navForeground / navBackgroundEnd | 4,50 | 11,93 | — | 13,75 | — |
| navBrand / navBackgroundEnd | 4,50 | 15,32 | — | 18,97 | — |
| navForeground / navGlow (світло меню) | 4,50 | 6,98 | — | 10,12 | — |
| navBrand / navGlow (світло меню) | 4,50 | 8,96 | — | 13,96 | — |
| navBrandTick / navBackground | 4,50 | 5,98 | — | 9,19 | — |
| surfaceBrand / surface | 4,50 | 12,86 | — | 16,75 | — |
| surfaceBrandTick / surface | 4,50 | 7,25 | — | 9,15 | — |
| navSelectedForeground / вибраний пункт: загальне | 4,50 | 9,10 | 10,40 | 9,10 | 10,65 |
| navSelectedForeground / вибраний пункт: гроші | 4,50 | 9,10 | 10,40 | 9,10 | 10,87 |
| navSelectedForeground / вибраний пункт: продаж | 4,50 | 9,10 | 10,40 | 9,10 | 10,76 |
| navSelectedForeground / вибраний пункт: закупівля | 4,50 | 9,10 | 10,40 | 9,10 | 10,99 |
| navSelectedForeground / вибраний пункт: майно й запаси | 4,50 | 9,10 | 10,40 | 9,10 | 11,04 |
| navSelectedForeground / вибраний пункт: люди | 4,50 | 9,10 | 10,40 | 9,10 | 10,79 |
| navSelectedForeground / вибраний пункт: податки | 4,50 | 9,10 | 10,40 | 9,10 | 10,68 |
| navSelectedForeground / вибраний пункт: звітність | 4,50 | 9,10 | 10,40 | 9,10 | 10,94 |
| navSelectedForeground / вибраний пункт: службові | 4,50 | 9,10 | 10,40 | 9,10 | 11,04 |
| onSurface / fieldReadOnlyFill | 4,50 | 15,18 | 15,69 | 13,38 | 13,36 |
| onSurface / overlay (список під полем) | 4,50 | 16,66 | 17,29 | 12,57 | 14,82 |
| onSurfaceVariant / overlay | 4,50 | 6,31 | 7,67 | 7,47 | 7,82 |
| primary / overlay («Створити») | 4,50 | 8,19 | 8,31 | 8,97 | 9,18 |
| fieldHint (підказка в полі) / dialog | 4,50 | 5,03 | 5,72 | 5,51 | 6,22 |
| primary / dialog (посилання) | 4,50 | 8,19 | 8,31 | 8,97 | 9,18 |
| focusRing / surface (підпис поля у фокусі) | 4,50 | 7,25 | 8,31 | 7,79 | 9,18 |
| focusRing / page (підпис поля у фокусі) | 4,50 | 6,78 | 7,34 | 8,47 | 8,57 |
| focusRing / dialog (підпис поля у фокусі) | 4,50 | 7,25 | 8,31 | 6,77 | 9,18 |
| error / dialog (помилка поля) | 4,50 | 6,54 | 6,54 | 7,39 | 7,06 |
| tertiary / dialog (попередження під полем) | 4,50 | 6,85 | 6,51 | 7,73 | 8,22 |
| success / dialog | 4,50 | 5,84 | 5,74 | 8,74 | 6,67 |
| warning / dialog | 4,50 | 5,93 | 5,69 | 8,11 | 5,90 |
| navMuted / navBackground (розділ не використовується) | 3,00 | 4,08 | 4,99 | 4,97 | 3,65 |
| navMuted / navBackgroundEnd (розділ не використовується) | 3,00 | 5,71 | — | 5,61 | — |
| outline / surface (рамка поля) | 3,00 | 3,28 | 3,79 | 4,24 | 4,20 |
| outline / page | 3,00 | 3,07 | 3,34 | 4,62 | 3,92 |
| outline / dialog (рамка поля в діалозі) | 3,00 | 3,28 | 3,79 | 3,69 | 4,20 |
| fieldRequiredEmpty / dialog | 3,00 | 4,18 | 3,99 | 8,11 | 4,45 |
| focusRing / selection (курсор, смуга рядка) | 3,00 | 6,05 | 6,60 | 4,35 | 7,46 |
| tertiary / selection (знайдене пошуком у вибраному рядку) | 3,00 | 5,72 | 5,17 | 4,97 | 6,69 |
| primary / surface (кнопка на тлі) | 3,00 | 8,19 | 8,31 | 10,32 | 9,18 |
| primary / page | 3,00 | 7,66 | 7,34 | 11,24 | 8,57 |
| fieldRequiredEmpty / surface | 3,00 | 4,18 | 3,99 | 9,34 | 4,45 |
| error / surface (рамка помилки) | 3,00 | 6,54 | 6,54 | 8,51 | 7,06 |
| favourite (зірка) / surface | 3,00 | 4,31 | 3,73 | 10,99 | 4,37 |
| accent загальне / navBackground | 3,00 | 6,81 | 6,25 | 9,42 | 7,35 |
| pageAccent загальне / topBar | 3,00 | 5,34 | 8,31 | 9,38 | 5,05 |
| accent гроші / navBackground | 3,00 | 6,30 | 6,64 | 8,04 | 5,52 |
| pageAccent гроші / topBar | 3,00 | 4,92 | 5,47 | 8,01 | 5,05 |
| accent продаж / navBackground | 3,00 | 6,96 | 6,64 | 10,49 | 6,51 |
| pageAccent продаж / topBar | 3,00 | 4,79 | 5,02 | 10,45 | 5,05 |
| accent закупівля / navBackground | 3,00 | 6,51 | 6,51 | 8,43 | 4,78 |
| pageAccent закупівля / topBar | 3,00 | 4,71 | 5,18 | 8,40 | 5,05 |
| accent майно й запаси / navBackground | 3,00 | 6,79 | 7,28 | 10,47 | 4,82 |
| pageAccent майно й запаси / topBar | 3,00 | 4,58 | 4,92 | 10,43 | 5,05 |
| accent люди / navBackground | 3,00 | 6,27 | 5,90 | 7,82 | 6,14 |
| pageAccent люди / topBar | 3,00 | 5,95 | 7,10 | 7,79 | 5,05 |
| accent податки / navBackground | 3,00 | 6,10 | 5,99 | 7,39 | 6,39 |
| pageAccent податки / topBar | 3,00 | 5,80 | 6,29 | 7,36 | 5,05 |
| accent звітність / navBackground | 3,00 | 6,65 | 6,45 | 9,81 | 5,28 |
| pageAccent звітність / topBar | 3,00 | 6,85 | 5,93 | 9,77 | 5,05 |
| accent службові / navBackground | 3,00 | 6,39 | 6,23 | 8,08 | 4,99 |
| pageAccent службові / topBar | 3,00 | 4,99 | 5,91 | 8,05 | 5,05 |
| navSelectedBar / вибраний пункт: загальне | 3,00 | 3,96 | 4,62 | 3,96 | 6,09 |
| navSelectedBar / вибраний пункт: гроші | 3,00 | 3,96 | 4,62 | 3,96 | 6,21 |
| navSelectedBar / вибраний пункт: продаж | 3,00 | 3,96 | 4,62 | 3,96 | 6,15 |
| navSelectedBar / вибраний пункт: закупівля | 3,00 | 3,96 | 4,62 | 3,96 | 6,28 |
| navSelectedBar / вибраний пункт: майно й запаси | 3,00 | 3,96 | 4,62 | 3,96 | 6,31 |
| navSelectedBar / вибраний пункт: люди | 3,00 | 3,96 | 4,62 | 3,96 | 6,17 |
| navSelectedBar / вибраний пункт: податки | 3,00 | 3,96 | 4,62 | 3,96 | 6,10 |
| navSelectedBar / вибраний пункт: звітність | 3,00 | 3,96 | 4,62 | 3,96 | 6,25 |
| navSelectedBar / вибраний пункт: службові | 3,00 | 3,96 | 4,62 | 3,96 | 6,31 |
| chartSeries загальне / surface | 3,00 | 5,34 | 8,31 | 9,38 | 9,18 |
| chartSeries гроші / surface | 3,00 | 4,92 | 5,47 | 8,01 | 6,89 |
| chartSeries закупівля / surface | 3,00 | 4,71 | 5,18 | 8,40 | 5,97 |
| chartSeries люди / surface | 3,00 | 5,95 | 7,10 | 7,79 | 7,66 |
| chartSeries податки / surface | 3,00 | 5,80 | 6,29 | 7,36 | 7,98 |
| chartSeries запаси / surface | 3,00 | 4,58 | 4,92 | 10,43 | 6,02 |
| aiMark / topBar (кнопка ШІ) | 3,00 | 6,58 | 8,24 | 9,52 | 7,24 |
| aiMark / surface (позначка в заголовку панелі) | 3,00 | 6,58 | 8,24 | 9,52 | 7,24 |
