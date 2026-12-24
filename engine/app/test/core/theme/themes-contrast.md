# Контраст тем інтерфейсу

> Згенеровано тестом `engine/app/test/core/theme/theme_contrast_test.dart` (`THEMES_UPDATE=1 flutter test test/core/theme/theme_contrast_test.dart`); не правити руками.

Пороги WCAG 2.2 AA: текст — 4,5 : 1 (SC 1.4.3), рамки полів, рамка фокуса, значки й смуги — 3 : 1 (SC 1.4.11). Великого тексту в клієнті немає. Колір, що лежить на іншому з прозорістю, спершу накладено на тло. Пару нижче порога тест не пропускає.

| Пара (колір / тло) | Поріг | virno | Скарбниця | Вечірня | Каламар |
|---|---|---|---|---|---|
| onSurface / surface | 4,50 | 16,66 | 17,29 | 13,94 | 14,82 |
| onSurface / page | 4,50 | 15,57 | 15,26 | 14,84 | 13,83 |
| onSurface / gridStripe | 4,50 | 15,85 | 16,11 | 13,03 | 13,96 |
| onSurface / gridHeader | 4,50 | 14,57 | 13,79 | 10,27 | 12,54 |
| onSurface / surfaceContainerHighest | 4,50 | 12,88 | 12,51 | 8,64 | 11,32 |
| onSurfaceVariant / surface | 4,50 | 7,00 | 7,67 | 9,12 | 7,82 |
| onSurfaceVariant / page | 4,50 | 6,54 | 6,77 | 9,71 | 7,30 |
| onSurfaceVariant / gridStripe | 4,50 | 6,66 | 7,14 | 8,52 | 7,37 |
| onSurfaceVariant / gridHeader | 4,50 | 6,12 | 6,11 | 6,72 | 6,62 |
| onSurface / selection (primaryContainer) | 4,50 | 13,47 | 13,72 | 7,33 | 12,04 |
| fieldHint (підказка в полі) / surface | 4,50 | 5,83 | 5,72 | 6,38 | 6,22 |
| gridHeaderText / gridHeader | 4,50 | 10,67 | 11,09 | 7,28 | 10,78 |
| onPrimary / primary (кнопка) | 4,50 | 8,63 | 8,31 | 10,04 | 9,58 |
| primary / surface (посилання) | 4,50 | 8,63 | 8,31 | 9,01 | 9,18 |
| grandTotal («Всього») / surface | 4,50 | 8,63 | 8,31 | 9,01 | 9,18 |
| onPrimaryContainer / primaryContainer | 4,50 | 11,69 | 11,43 | 6,90 | 11,16 |
| onSecondaryContainer / secondaryContainer (рядок підсумку) | 4,50 | 11,22 | 13,98 | 8,64 | 12,09 |
| onTertiaryContainer / tertiaryContainer | 4,50 | 9,97 | 9,95 | 9,16 | 12,33 |
| onTertiary / tertiary (знайдене пошуком у вибраному рядку) | 4,50 | 6,85 | 6,51 | 7,35 | 8,58 |
| error / surface (від'ємне, помилка поля) | 4,50 | 6,54 | 6,54 | 6,27 | 7,06 |
| error / gridStripe | 4,50 | 6,22 | 6,09 | 5,86 | 6,65 |
| onErrorContainer / errorContainer | 4,50 | 10,55 | 10,66 | 10,40 | 10,50 |
| success / surface (проведено) | 4,50 | 5,84 | 5,74 | 9,58 | 6,67 |
| success / gridStripe | 4,50 | 5,55 | 5,35 | 8,96 | 6,28 |
| onSuccessContainer / successContainer | 4,50 | 10,36 | 10,41 | 9,93 | 9,98 |
| warning / surface (увага) | 4,50 | 5,93 | 5,69 | 6,81 | 5,90 |
| warning / gridStripe | 4,50 | 5,64 | 5,30 | 6,37 | 5,56 |
| onWarningContainer / warningContainer | 4,50 | 10,50 | 10,84 | 9,50 | 9,84 |
| tertiary / surface (очікує) | 4,50 | 6,85 | 6,51 | 6,60 | 8,22 |
| debit / surface | 4,50 | 6,96 | 7,70 | 9,01 | 8,38 |
| credit / surface | 4,50 | 6,79 | 7,73 | 10,44 | 7,46 |
| debit / gridStripe | 4,50 | 6,62 | 7,17 | 8,43 | 7,89 |
| credit / gridStripe | 4,50 | 6,47 | 7,21 | 9,76 | 7,03 |
| debit / selection | 4,50 | 5,63 | 6,11 | 4,74 | 6,81 |
| credit / selection | 4,50 | 5,50 | 6,14 | 5,49 | 6,07 |
| deletedRowText / surface | 4,50 | 5,83 | 5,56 | 5,59 | 5,47 |
| deletedRowText / gridStripe | 4,50 | 5,54 | 5,19 | 5,22 | 5,15 |
| onInverseSurface / inverseSurface (снекбар) | 4,50 | 11,70 | 13,76 | 13,94 | 12,55 |
| onTooltip / tooltip | 4,50 | 15,15 | 13,76 | 13,94 | 12,55 |
| onAiMark / aiMark (позначка ШІ) | 4,50 | 6,58 | 8,24 | 8,45 | 7,24 |
| navForeground / navBackground | 4,50 | 10,02 | 10,29 | 11,02 | 10,21 |
| navBrand / navBackground | 4,50 | 12,86 | 15,56 | 11,63 | 7,35 |
| navBrandTick / navBackground | 4,50 | 7,03 | — | — | — |
| surfaceBrand / surface | 4,50 | 12,86 | — | — | — |
| surfaceBrandTick / surface | 4,50 | 7,25 | — | — | — |
| navSelectedForeground / вибраний пункт: загальне | 4,50 | 9,10 | 10,40 | 9,30 | 10,65 |
| navSelectedForeground / вибраний пункт: гроші | 4,50 | 9,10 | 10,40 | 9,30 | 10,87 |
| navSelectedForeground / вибраний пункт: продаж | 4,50 | 9,10 | 10,40 | 9,07 | 10,76 |
| navSelectedForeground / вибраний пункт: закупівля | 4,50 | 9,10 | 10,40 | 10,33 | 10,99 |
| navSelectedForeground / вибраний пункт: майно й запаси | 4,50 | 9,10 | 10,40 | 8,73 | 11,04 |
| navSelectedForeground / вибраний пункт: люди | 4,50 | 9,10 | 10,40 | 11,16 | 10,79 |
| navSelectedForeground / вибраний пункт: податки | 4,50 | 9,10 | 10,40 | 11,45 | 10,68 |
| navSelectedForeground / вибраний пункт: звітність | 4,50 | 9,10 | 10,40 | 8,47 | 10,94 |
| navSelectedForeground / вибраний пункт: службові | 4,50 | 9,10 | 10,40 | 10,03 | 11,04 |
| onSurface / fieldReadOnlyFill | 4,50 | 15,15 | 15,69 | 12,49 | 13,36 |
| onSurface / overlay (список під полем) | 4,50 | 16,66 | 17,29 | 10,27 | 14,82 |
| onSurfaceVariant / overlay | 4,50 | 7,00 | 7,67 | 6,72 | 7,82 |
| primary / overlay («Створити») | 4,50 | 8,63 | 8,31 | 6,64 | 9,18 |
| fieldHint (підказка в полі) / dialog | 4,50 | 5,10 | 4,56 | 4,70 | 5,26 |
| primary / dialog (підпис поля у фокусі, посилання) | 4,50 | 7,55 | 6,63 | 6,64 | 7,77 |
| error / dialog (помилка поля) | 4,50 | 5,72 | 5,21 | 4,62 | 5,97 |
| tertiary / dialog (попередження під полем) | 4,50 | 5,99 | 5,19 | 4,86 | 6,96 |
| success / dialog | 4,50 | 5,11 | 4,58 | 7,06 | 5,64 |
| warning / dialog | 4,50 | 5,19 | 4,53 | 5,02 | 4,99 |
| navMuted / navBackground (розділ не використовується) | 3,00 | 4,79 | 4,99 | 4,78 | 3,65 |
| outline / surface (рамка поля) | 3,00 | 3,81 | 3,79 | 4,39 | 4,20 |
| outline / page | 3,00 | 3,56 | 3,34 | 4,68 | 3,92 |
| outline / dialog (рамка поля в діалозі) | 3,00 | 3,33 | 3,02 | 3,24 | 3,55 |
| focusRing / dialog | 3,00 | 6,34 | 6,63 | 6,64 | 7,77 |
| fieldRequiredEmpty / dialog | 3,00 | 3,66 | 3,18 | 5,02 | 3,76 |
| focusRing / surface | 3,00 | 7,25 | 8,31 | 9,01 | 9,18 |
| focusRing / selection (курсор, смуга рядка) | 3,00 | 5,86 | 6,60 | 4,74 | 7,46 |
| tertiary / selection (знайдене пошуком у вибраному рядку) | 3,00 | 5,54 | 5,17 | 3,47 | 6,69 |
| primary / surface (кнопка на тлі) | 3,00 | 8,63 | 8,31 | 9,01 | 9,18 |
| primary / page | 3,00 | 8,06 | 7,34 | 9,60 | 8,57 |
| fieldRequiredEmpty / surface | 3,00 | 4,18 | 3,99 | 6,81 | 4,45 |
| error / surface (рамка помилки) | 3,00 | 6,54 | 6,54 | 6,27 | 7,06 |
| favourite (зірка) / surface | 3,00 | 4,31 | 3,73 | 10,44 | 4,37 |
| accent загальне / navBackground | 3,00 | 8,00 | 6,25 | 10,04 | 7,35 |
| pageAccent загальне / topBar | 3,00 | 5,34 | 8,31 | 9,01 | 5,05 |
| accent гроші / navBackground | 3,00 | 7,41 | 6,64 | 9,90 | 5,52 |
| pageAccent гроші / topBar | 3,00 | 4,92 | 5,47 | 8,89 | 5,05 |
| accent продаж / navBackground | 3,00 | 8,18 | 6,64 | 10,68 | 6,51 |
| pageAccent продаж / topBar | 3,00 | 4,79 | 5,02 | 9,58 | 5,05 |
| accent закупівля / navBackground | 3,00 | 7,66 | 6,51 | 7,59 | 4,78 |
| pageAccent закупівля / topBar | 3,00 | 4,71 | 5,18 | 6,81 | 5,05 |
| accent майно й запаси / navBackground | 3,00 | 7,98 | 7,28 | 11,63 | 4,82 |
| pageAccent майно й запаси / topBar | 3,00 | 4,58 | 4,92 | 10,44 | 5,05 |
| accent люди / navBackground | 3,00 | 7,37 | 5,90 | 5,82 | 6,14 |
| pageAccent люди / topBar | 3,00 | 5,95 | 7,10 | 5,23 | 5,05 |
| accent податки / navBackground | 3,00 | 7,17 | 5,99 | 5,77 | 6,39 |
| pageAccent податки / topBar | 3,00 | 5,80 | 6,29 | 5,18 | 5,05 |
| accent звітність / navBackground | 3,00 | 7,82 | 6,45 | 12,60 | 5,28 |
| pageAccent звітність / topBar | 3,00 | 6,85 | 5,93 | 11,31 | 5,05 |
| accent службові / navBackground | 3,00 | 7,52 | 6,23 | 7,88 | 4,99 |
| pageAccent службові / topBar | 3,00 | 4,99 | 5,91 | 7,07 | 5,05 |
| navSelectedBar / вибраний пункт: загальне | 3,00 | 3,96 | 4,62 | — | 6,09 |
| navSelectedBar / вибраний пункт: гроші | 3,00 | 3,96 | 4,62 | — | 6,21 |
| navSelectedBar / вибраний пункт: продаж | 3,00 | 3,96 | 4,62 | — | 6,15 |
| navSelectedBar / вибраний пункт: закупівля | 3,00 | 3,96 | 4,62 | — | 6,28 |
| navSelectedBar / вибраний пункт: майно й запаси | 3,00 | 3,96 | 4,62 | — | 6,31 |
| navSelectedBar / вибраний пункт: люди | 3,00 | 3,96 | 4,62 | — | 6,17 |
| navSelectedBar / вибраний пункт: податки | 3,00 | 3,96 | 4,62 | — | 6,10 |
| navSelectedBar / вибраний пункт: звітність | 3,00 | 3,96 | 4,62 | — | 6,25 |
| navSelectedBar / вибраний пункт: службові | 3,00 | 3,96 | 4,62 | — | 6,31 |
| chartSeries загальне / surface | 3,00 | 5,34 | 8,31 | 9,01 | 9,18 |
| chartSeries гроші / surface | 3,00 | 4,92 | 5,47 | 8,89 | 6,89 |
| chartSeries закупівля / surface | 3,00 | 4,71 | 5,18 | 6,81 | 5,97 |
| chartSeries люди / surface | 3,00 | 5,95 | 7,10 | 5,23 | 7,66 |
| chartSeries податки / surface | 3,00 | 5,80 | 6,29 | 5,18 | 7,98 |
| chartSeries запаси / surface | 3,00 | 4,58 | 4,92 | 10,44 | 6,02 |
| aiMark / topBar (кнопка ШІ) | 3,00 | 6,58 | 8,24 | 8,45 | 7,24 |
| aiMark / surface (позначка в заголовку панелі) | 3,00 | 6,58 | 8,24 | 8,45 | 7,24 |
