// The read-only tabs of «Особова справа»: «Загальне», «Кадрова історія»,
// «Час», «Друк».
import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/json.dart';
import '../../../core/providers.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../shell/routes.dart';
import '../hr_api.dart';
import '../year_strip.dart';
import '../../../core/format/plural.dart';

/// A value of the card as text: «—» for none, a date as `dd.mm.yyyy`, a
/// reference by its name.
String personalFileText(Object? v) {
  if (v == null) return '—';
  if (v is Map) return JsonReader(asJsonMap(v)).stringOr('name', '—');
  final s = v.toString();
  if (s.isEmpty) return '—';
  if (RegExp(r'^\d{4}-\d{2}-\d{2}$').hasMatch(s)) return Fmt.date(s);
  return s;
}

/// «Загальне»: the employee, the terms on the date and the person.
class PersonalFileGeneralTab extends StatelessWidget {
  const PersonalFileGeneralTab({
    super.key,
    required this.card,
    required this.onOpenEmployee,
    required this.onOpenPerson,
  });

  final PersonalCard card;
  final VoidCallback onOpenEmployee;
  final VoidCallback onOpenPerson;

  @override
  Widget build(BuildContext context) {
    final e = JsonReader(card.employee);
    final t = JsonReader(card.terms ?? const {});
    final p = card.person;
    final pd = JsonReader(p);
    return ListView(
      key: const Key('personal-file-general'),
      padding: DsPage.body,
      children: [
        for (final d in card.deadlines)
          Padding(
            padding: const EdgeInsets.only(bottom: DsSpace.md),
            child: NoticeBanner(
              tone: StatusTone.warning,
              text: '${d.label}: ${Fmt.date(d.date)}',
            ),
          ),
        Wrap(
          spacing: DsPage.gap,
          runSpacing: DsPage.gap,
          children: [
            TitledCard(
              key: const Key('personal-file-employee-card'),
              title: 'Працівник',
              icon: Icons.badge_outlined,
              width: 420,
              actions: [
                TextButton(
                  onPressed: onOpenEmployee,
                  child: const Text('Відкрити картку'),
                ),
              ],
              child: KeyValueList(
                items: [
                  KeyValue('Табельний номер', personalFileText(e['tabNumber'])),
                  KeyValue('РНОКПП', personalFileText(e['rnokpp'])),
                  KeyValue(
                    'Вид зайнятості',
                    personalFileText(e[r'employment$'] ?? e['employment']),
                  ),
                  KeyValue('Прийнято', personalFileText(e['hireDate'])),
                  KeyValue('Звільнено', personalFileText(e['dismissalDate'])),
                  KeyValue(
                    'Трудовий договір',
                    personalFileText(e[r'contractKind$'] ?? e['contractKind']),
                  ),
                  KeyValue('Договір до', personalFileText(e['contractEnd'])),
                  KeyValue(
                    'Випробування до',
                    personalFileText(e['probationEnd']),
                  ),
                ],
              ),
            ),
            TitledCard(
              key: const Key('personal-file-terms'),
              title: 'Умови на дату',
              icon: Icons.work_outline,
              width: 420,
              child: card.terms == null
                  ? Text(
                      'На цю дату працівник не працює',
                      style: DsText.muted(context),
                    )
                  : KeyValueList(
                      items: [
                        KeyValue(
                          'Підрозділ',
                          personalFileText(t[r'division$']),
                        ),
                        KeyValue('Посада', personalFileText(t[r'position$'])),
                        KeyValue('Оклад', Fmt.amount(t['salary'])),
                        KeyValue('Ставка', Fmt.decimal(t['rate'])),
                        KeyValue(
                          'Графік роботи',
                          t['schedule'] == null
                              ? "П'ятиденний робочий тиждень, 40 год"
                              : personalFileText(t['schedule']),
                        ),
                      ],
                    ),
            ),
            TitledCard(
              key: const Key('personal-file-person'),
              title: 'Фізична особа',
              icon: Icons.person_outline,
              width: 420,
              actions: [
                TextButton(
                  onPressed: onOpenPerson,
                  child: const Text('Відкрити'),
                ),
              ],
              child: KeyValueList(
                items: [
                  KeyValue('ПІБ', personalFileText(pd.optString('name'))),
                  KeyValue(
                    'Дата народження',
                    personalFileText(pd['birthDate']),
                  ),
                  KeyValue(
                    'Місце народження',
                    personalFileText(pd['birthPlace']),
                  ),
                  KeyValue('Паспорт', personalFileText(pd['passport'])),
                  KeyValue(
                    'Адреса реєстрації',
                    personalFileText(pd['addressRegistered'] ?? pd['address']),
                  ),
                  KeyValue(
                    'Фактична адреса',
                    personalFileText(pd['addressActual']),
                  ),
                  KeyValue(
                    'Сімейний стан',
                    personalFileText(
                      pd[r'maritalStatus$'] ?? pd['maritalStatus'],
                    ),
                  ),
                  KeyValue('Телефон', personalFileText(pd['phone'])),
                  KeyValue(
                    'Освіта',
                    counted(
                      pd.mapList('education').length,
                      'запис',
                      'записи',
                      'записів',
                    ),
                  ),
                  KeyValue(
                    'Склад сім\'ї',
                    counted(
                      pd.mapList('family').length,
                      'особа',
                      'особи',
                      'осіб',
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ],
    );
  }
}

/// «Кадрова історія»: the employee's orders; Enter opens the document.
class PersonalFileHistoryTab extends ConsumerWidget {
  const PersonalFileHistoryTab({super.key, required this.card});

  final PersonalCard card;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final types = ref.watch(documentTypesProvider).value ?? const [];
    String typeLabel(String code) =>
        types.where((t) => t.code == code).firstOrNull?.label ?? code;
    return DenseTable<HrEvent>(
      key: const Key('personal-file-history-table'),
      rows: card.history,
      sortPrefsId: 'hr.personalFile.history',
      emptyText: 'Кадрових наказів немає',
      onActivate: (_, e) => unawaited(context.push(AppRoutes.document(e.doc))),
      columns: [
        GridColumn(
          id: 'effectiveDate',
          role: ColumnRole.code,
          label: 'Діє з',
          value: (e) => Fmt.date(e.effectiveDate),
        ),
        GridColumn(
          id: 'number',
          role: ColumnRole.code,
          label: 'Номер',
          value: (e) => e.number,
        ),
        GridColumn(
          id: 'docType',
          label: 'Документ',
          value: (e) => typeLabel(e.docType),
          flex: 2,
        ),
        GridColumn(
          id: 'eventLabel',
          role: ColumnRole.code,
          label: 'Подія',
          value: (e) => e.eventLabel,
        ),
        GridColumn(
          id: 'summary',
          label: 'Зміст',
          value: (e) => e.summary,
          flex: 5,
          tooltip: (e) => e.summary.replaceAll('; ', '\n'),
        ),
      ],
    );
  }
}

/// «Час»: the absences in the year of the date, on a strip and in a table.
class PersonalFileTimeTab extends StatelessWidget {
  const PersonalFileTimeTab({
    super.key,
    required this.card,
    required this.date,
  });

  final PersonalCard card;
  final String date;

  @override
  Widget build(BuildContext context) {
    final year = int.parse(date.substring(0, 4));
    final inYear = [
      for (final a in card.absences)
        if (a.from.compareTo('$year-12-31') <= 0 &&
            a.to.compareTo('$year-01-01') >= 0)
          a,
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: DsPage.toolbar,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SectionTitle.minor('Відсутності за $year рік'),
              const SizedBox(height: DsSpace.sm),
              const YearStripHeader(),
              SizedBox(
                height: DsSize.control,
                child: YearStrip(
                  key: const Key('personal-file-time-strip'),
                  year: year,
                  spans: [
                    for (final a in inYear)
                      YearSpan(from: a.from, to: a.to, label: a.kind),
                  ],
                ),
              ),
            ],
          ),
        ),
        Expanded(
          child: DenseTable<HrAbsence>(
            semanticsId: 'hr.personalFile.absences',
            key: const Key('personal-file-absences'),
            rows: inYear,
            emptyText: 'Відсутностей у $year році немає',
            onActivate: (_, a) =>
                unawaited(context.push(AppRoutes.document(a.doc))),
            columns: [
              GridColumn(
                id: 'kind',
                label: 'Вид',
                value: (a) => a.kind,
                flex: 2,
              ),
              GridColumn(
                id: 'from',
                role: ColumnRole.date,
                label: 'З',
                value: (a) => Fmt.date(a.from),
              ),
              GridColumn(
                id: 'to',
                role: ColumnRole.date,
                label: 'По',
                value: (a) => Fmt.date(a.to),
              ),
              GridColumn(
                id: 'days',
                role: ColumnRole.amount,
                label: 'Днів',
                value: (a) {
                  final f = DateTime.tryParse(a.from);
                  final t = DateTime.tryParse(a.to);
                  return f == null || t == null
                      ? ''
                      : '${t.difference(f).inDays + 1}';
                },
              ),
              GridColumn(
                id: 'number',
                label: 'Документ',
                value: (a) => a.number,
                flex: 1,
              ),
            ],
          ),
        ),
      ],
    );
  }
}

/// «Друк»: П-2 by the action «Друк» of the page (Ctrl+P).
class PersonalFilePrintTab extends StatelessWidget {
  const PersonalFilePrintTab({super.key});

  @override
  Widget build(BuildContext context) => ListView(
    padding: DsPage.body,
    children: [
      TitledCard(
        title: 'Особова картка працівника (П-2)',
        icon: Icons.print_outlined,
        width: DsPage.cardMaxWidth,
        actions: const [
          ActionButtons(only: ['printCard']),
          ActionMoreButton(),
        ],
        child: Text(
          'Дані картки на дату, обрану праворуч від вкладок: освіта, сім\'я, '
          'військовий облік, призначення й переведення, відпустки.',
          style: DsText.muted(context),
        ),
      ),
      const SizedBox(height: DsPage.gap),
      const NoticeBanner(
        tone: StatusTone.info,
        text:
            'Повідомлення про обробку персональних даних і довідку з місця '
            'роботи сервер ще не друкує.',
      ),
    ],
  );
}
