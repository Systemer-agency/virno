# Контраст тем інтерфейсу

> Згенеровано тестом `engine/app/test/core/theme/theme_contrast_test.dart` (`THEMES_UPDATE=1 flutter test test/core/theme/theme_contrast_test.dart`); не правити руками.

Пороги WCAG 2.2 AA: текст — 4,5 : 1 (SC 1.4.3), рамки полів, рамка фокуса, значки й смуги — 3 : 1 (SC 1.4.11). Великого тексту в клієнті немає. Колір, що лежить на іншому з прозорістю, спершу накладено на тло. Пару нижче порога тест не пропускає.

| Пара (колір / тло) | Поріг | virno | Біла | Темна | Контраст |
|---|---|---|---|---|---|
| onSurface / surface | 4,50 | 16,69 | 16,69 | 15,27 | 21,00 |
| onSurface / page | 4,50 | 15,27 | 16,69 | 16,76 | 21,00 |
| onSurface / gridHeader | 4,50 | 15,27 | 15,67 | 14,25 | 19,30 |
| onSurface / surfaceContainerHighest | 4,50 | 13,31 | 13,31 | 10,93 | 17,12 |
| onSurfaceVariant / surface | 4,50 | 6,87 | 6,87 | 9,13 | 12,60 |
| onSurfaceVariant / page | 4,50 | 6,29 | 6,87 | 10,03 | 12,60 |
| onSurfaceVariant / gridHeader | 4,50 | 6,29 | 6,45 | 8,52 | 11,58 |
| onSurface / selection (primaryContainer) | 4,50 | 14,63 | 14,63 | 8,00 | 16,83 |
| fieldHint (підказка в полі) / surface | 4,50 | 5,25 | 5,25 | 6,58 | 8,09 |
| gridHeaderText / gridHeader | 4,50 | 6,29 | 6,45 | 8,52 | 19,30 |
| onPrimary / primary (кнопка) | 4,50 | 16,69 | 16,69 | 15,27 | 21,00 |
| primary / surface (посилання) | 4,50 | 16,69 | 16,69 | 15,27 | 21,00 |
| grandTotal («Всього») / surface | 4,50 | 16,69 | 16,69 | 15,27 | 21,00 |
| onPrimaryContainer / primaryContainer | 4,50 | 14,63 | 14,63 | 8,00 | 16,83 |
| onSecondaryContainer / secondaryContainer (рядок підсумку) | 4,50 | 13,31 | 13,31 | 10,93 | 17,12 |
| onTertiaryContainer / tertiaryContainer | 4,50 | 7,59 | 7,59 | 9,32 | 7,59 |
| onTertiary / tertiary (знайдене пошуком у вибраному рядку) | 4,50 | 8,65 | 8,65 | 11,73 | 10,86 |
| error / surface (від'ємне, помилка поля) | 4,50 | 9,11 | 9,11 | 9,77 | 9,75 |
| onErrorContainer / errorContainer | 4,50 | 7,36 | 7,36 | 9,73 | 7,36 |
| success / surface (проведено) | 4,50 | 9,11 | 9,11 | 10,96 | 11,57 |
| onSuccessContainer / successContainer | 4,50 | 7,85 | 7,85 | 8,91 | 9,97 |
| warning / surface (увага) | 4,50 | 8,65 | 8,65 | 11,73 | 10,86 |
| onWarningContainer / warningContainer | 4,50 | 7,59 | 7,59 | 9,32 | 9,53 |
| tertiary / surface (очікує) | 4,50 | 8,65 | 8,65 | 11,73 | 10,86 |
| debit / surface | 4,50 | 16,69 | 16,69 | 15,27 | 21,00 |
| credit / surface | 4,50 | 6,87 | 6,87 | 9,13 | 10,86 |
| debit / selection | 4,50 | 14,63 | 14,63 | 8,00 | 16,83 |
| credit / selection | 4,50 | 6,03 | 6,03 | 4,79 | 8,71 |
| deletedRowText / surface | 4,50 | 6,87 | 6,87 | 6,58 | 12,60 |
| onInverseSurface / inverseSurface (снекбар) | 4,50 | 16,69 | 16,69 | 15,27 | 21,00 |
| onTooltip / tooltip | 4,50 | 16,69 | 16,69 | 15,27 | 21,00 |
| onAiMark / aiMark (позначка ШІ) | 4,50 | 16,69 | 16,69 | 15,27 | 21,00 |
| navForeground / navBackground | 4,50 | 16,69 | 14,63 | 15,27 | 21,00 |
| navBrand / navBackground | 4,50 | 16,69 | 14,63 | 16,69 | 21,00 |
| navMuted / navBackground | 4,50 | 9,13 | 6,02 | 9,13 | 15,01 |
| navForeground / navField (місяць, пошук) | 4,50 | 11,95 | 16,69 | 10,93 | 13,60 |
| navMuted / navField (пошук) | 4,50 | 6,54 | 6,87 | 6,54 | 9,72 |
| navForeground / topBar | 4,50 | 16,69 | 14,63 | 15,27 | 21,00 |
| navMuted / topBar | 4,50 | 9,13 | 6,02 | 9,13 | 15,01 |
| navSelectedForeground / navSelectedBackground (вибраний розділ) | 4,50 | 15,27 | 16,69 | 16,76 | 16,83 |
| onBrandGround / brandGround (зелена смуга) | 4,50 | 4,86 | 4,86 | 4,86 | 6,12 |
| onSurface / fieldReadOnlyFill | 4,50 | 14,12 | 14,94 | 13,05 | 17,12 |
| onSurface / overlay (список під полем) | 4,50 | 16,69 | 16,69 | 14,25 | 21,00 |
| onSurfaceVariant / overlay | 4,50 | 6,87 | 6,87 | 8,52 | 12,60 |
| primary / overlay («Створити») | 4,50 | 16,69 | 16,69 | 14,25 | 21,00 |
| fieldHint (підказка в полі) / dialog | 4,50 | 5,25 | 5,25 | 6,14 | 8,09 |
| primary / dialog (посилання) | 4,50 | 16,69 | 16,69 | 14,25 | 21,00 |
| focusRing / surface (підпис поля у фокусі) | 4,50 | 16,69 | 16,69 | 15,27 | 21,00 |
| focusRing / page (підпис поля у фокусі) | 4,50 | 15,27 | 16,69 | 16,76 | 21,00 |
| focusRing / dialog (підпис поля у фокусі) | 4,50 | 16,69 | 16,69 | 14,25 | 21,00 |
| error / dialog (помилка поля) | 4,50 | 9,11 | 9,11 | 9,12 | 9,75 |
| tertiary / dialog (попередження під полем) | 4,50 | 8,65 | 8,65 | 10,95 | 10,86 |
| success / dialog | 4,50 | 9,11 | 9,11 | 10,23 | 11,57 |
| warning / dialog | 4,50 | 8,65 | 8,65 | 10,95 | 10,86 |
| check («звірено») / surface | 3,00 | 3,43 | 3,43 | 9,30 | 5,48 |
| check («звірено») / page | 3,00 | 3,14 | 3,43 | 10,21 | 5,48 |
| check («звірено») / selection | 3,00 | 3,01 | 3,01 | 4,87 | 4,39 |
| navCheck (логотип) / navBackground | 3,00 | 9,30 | 3,01 | 9,30 | 14,36 |
| brandGroundCheck / brandGround (зелена смуга) | 3,00 | 3,43 | 3,43 | 3,43 | 3,43 |
| outline / surface (рамка поля) | 3,00 | 4,03 | 4,03 | 5,52 | 21,00 |
| outline / page | 3,00 | 3,69 | 4,03 | 6,06 | 21,00 |
| outline / dialog (рамка поля в діалозі) | 3,00 | 4,03 | 4,03 | 5,15 | 21,00 |
| fieldRequiredEmpty / dialog | 3,00 | 5,93 | 5,93 | 10,95 | 5,93 |
| focusRing / selection (курсор, смуга рядка) | 3,00 | 14,63 | 14,63 | 8,00 | 16,83 |
| tertiary / selection (знайдене пошуком у вибраному рядку) | 3,00 | 7,58 | 7,58 | 6,15 | 8,71 |
| primary / surface (кнопка на тлі) | 3,00 | 16,69 | 16,69 | 15,27 | 21,00 |
| primary / page | 3,00 | 15,27 | 16,69 | 16,76 | 21,00 |
| fieldRequiredEmpty / surface | 3,00 | 5,93 | 5,93 | 11,73 | 5,93 |
| error / surface (рамка помилки) | 3,00 | 9,11 | 9,11 | 9,77 | 9,75 |
| favourite (зірка) / surface | 3,00 | 16,69 | 16,69 | 15,27 | 21,00 |
| chartSeries загальне / surface | 3,00 | 16,69 | 16,69 | 15,27 | 21,00 |
| chartSeries гроші / surface | 3,00 | 4,62 | 4,62 | 7,72 | 4,62 |
| chartSeries закупівля / surface | 3,00 | 3,18 | 3,18 | 7,35 | 5,32 |
| chartSeries люди / surface | 3,00 | 9,11 | 9,11 | 8,29 | 9,75 |
| chartSeries податки / surface | 3,00 | 3,21 | 3,21 | 6,82 | 4,65 |
| chartSeries запаси / surface | 3,00 | 5,32 | 5,32 | 7,59 | 6,85 |
| позначка ШІ / topBar | 3,00 | 16,69 | 14,63 | 15,27 | 21,00 |
| aiMark / surface (позначка в заголовку панелі) | 3,00 | 16,69 | 16,69 | 15,27 | 21,00 |
