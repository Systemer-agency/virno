import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart' show IconData;

import '../../core/format/period.dart';
import '../../core/ui/ds/ds.dart';
import '../../shell/screen_context.dart';
import 'helper_chat.dart';
import 'helper_screen.dart';

/// A ready function of the helper: one press instead of a long question.
@immutable
final class HelperFunction {
  const HelperFunction({
    required this.id,
    required this.icon,
    required this.label,
    required this.text,
    this.hint,
    this.begins = false,
  });

  /// A question that needs no explanation: it is its own label.
  const HelperFunction.question(this.id, this.label)
    : icon = DsIcons.question,
      text = label,
      hint = null,
      begins = false;

  /// `[a-z_]+`: the key of the function on the screen.
  final String id;
  final IconData icon;
  final String label;

  /// What it gives, in a few words.
  final String? hint;

  /// What is asked. The person sees it in the conversation.
  final String text;

  /// The [text] is only the beginning: it goes into the field, and the person
  /// says the rest.
  final bool begins;
}

/// The code of the catalog of counterparties.
const _counterparty = 'counterparty';

/// What the helper offers on [screen] before the first question, the most
/// useful first. [data]: the person allowed it to read the base; without that
/// (and on a server without a language model) it offers questions about the
/// program. [period] is the working month.
List<HelperFunction> helperFunctions(
  ScreenContext screen, {
  required bool data,
  required Period period,
}) {
  final error = freshError(screen);
  final object = screen.object;
  return [
    if (error != null)
      HelperFunction(
        id: 'error',
        icon: DsIcons.warning,
        label: 'Пояснити помилку',
        hint: 'Чому програма відмовила і що зробити',
        text: explainError(error.message),
      ),
    ...switch (object?.kind) {
      ScreenObjectKind.document => _ofDocument(object!, data: data),
      ScreenObjectKind.catalogItem => _ofItem(object!, data: data),
      ScreenObjectKind.report => _ofReport(data: data),
      null when data => _anywhere(period),
      null => const [
        HelperFunction.question('screen', 'Що можна зробити на цьому екрані?'),
        HelperFunction.question('start', 'З чого почати роботу в програмі?'),
        HelperFunction.question('closing', 'Як закрити місяць?'),
        HelperFunction.question('returns', 'Як оформити повернення?'),
      ],
    },
  ];
}

List<HelperFunction> _anywhere(Period period) {
  final month = '${period.label.toLowerCase()} року';
  return [
    HelperFunction(
      id: 'month',
      icon: DsIcons.chart,
      label: 'Підсумок місяця',
      hint: 'Виторг, витрати, гроші й борги',
      text:
          'Підсумуйте $month: виторг, витрати, гроші на рахунках і в касі, '
          'борги покупців і наші борги. Порівняйте з попереднім місяцем і '
          'назвіть, що варте уваги.',
    ),
    const HelperFunction(
      id: 'debtors',
      icon: DsIcons.coins,
      label: 'Хто нам винен',
      hint: 'Боржники від найбільшого, з прострочкою',
      text:
          'Хто нам винен? Перелічіть боржників від найбільшого боргу й '
          'скажіть, що прострочено.',
    ),
    const HelperFunction(
      id: 'taxes',
      icon: DsIcons.percentDoc,
      label: 'Податки й строки',
      hint: 'Що сплатити й подати найближчим часом',
      text:
          'Які податки сплатити і які звіти подати найближчим часом? Дайте '
          'суми й строки.',
    ),
    HelperFunction(
      id: 'closing',
      icon: DsIcons.calendarOk,
      label: 'Перевірити місяць',
      hint: 'Що заважає його закрити',
      text:
          'Що заважає закрити $month? Перевірте непроведені документи, '
          'від\'ємні залишки й кроки закриття та скажіть, з чого почати.',
    ),
    draftFunction,
    const HelperFunction(
      id: 'find',
      icon: DsIcons.docSearch,
      label: 'Знайти документ',
      hint: 'За контрагентом, сумою чи словами',
      text: 'Знайдіть документ: ',
      begins: true,
    ),
  ];
}

/// A new document from a description.
const draftFunction = HelperFunction(
  id: 'draft',
  icon: DsIcons.magic,
  label: 'Створити документ за описом',
  hint: 'Я заповню форму, а ви перевірите й запишете',
  text: 'Створіть документ: ',
  begins: true,
);

/// The open document from a description.
const fillFunction = HelperFunction(
  id: 'fill',
  icon: DsIcons.magic,
  label: 'Заповнити за описом',
  hint: 'Я заповню форму, а ви перевірите й запишете',
  text: 'Заповніть цей документ: ',
  begins: true,
);

/// What a report says, in words.
const conclusionFunction = HelperFunction(
  id: 'conclusion',
  icon: DsIcons.idea,
  label: 'Висновок зі звіту',
  hint: 'Головне в цих числах словами',
  text:
      'Зробіть висновок із цього звіту: що в ньому головне, що змінилося й що '
      'варте уваги.',
);

List<HelperFunction> _ofDocument(ScreenObject object, {required bool data}) => [
  if (object.posted) ...[
    if (data)
      const HelperFunction(
        id: 'entries',
        icon: DsIcons.scales,
        label: 'Пояснити проводки',
        hint: 'Що і чому змінив цей документ',
        text:
            'Поясніть проводки цього документа: що він змінив в обліку й чому.',
      )
    else
      const HelperFunction.question(
        'entries',
        'Які проводки робить цей документ?',
      ),
    if (data)
      const HelperFunction(
        id: 'next',
        icon: DsIcons.basedOn,
        label: 'Що далі за цим документом',
        hint: 'Оплата, податкова накладна, повернення',
        text:
            'Що далі за цим документом: чи його оплачено, які документи з ним '
            'пов\'язані й чого бракує?',
      ),
    const HelperFunction.question('fix', 'Як виправити проведений документ?'),
  ] else ...[
    if (data) fillFunction,
    if (data)
      const HelperFunction(
        id: 'check',
        icon: DsIcons.checks,
        label: 'Перевірити перед проведенням',
        hint: 'Чого бракує і чи проведеться',
        text:
            'Перевірте цей документ перед проведенням: чого бракує, чи '
            'сходяться суми, договір і рахунки, чи він проведеться.',
      ),
    const HelperFunction.question('how', 'Як заповнити цей документ?'),
    const HelperFunction.question('post', 'Що станеться, коли його провести?'),
  ],
];

List<HelperFunction> _ofItem(ScreenObject object, {required bool data}) => [
  if (data && object.type == _counterparty && object.id != null) ...[
    const HelperFunction(
      id: 'settlements',
      icon: DsIcons.coins,
      label: 'Розрахунки з контрагентом',
      hint: 'Хто кому винен і за що',
      text:
          'Які в нас розрахунки з цим контрагентом: хто кому винен, за якими '
          'документами й чи є прострочене?',
    ),
    const HelperFunction(
      id: 'reminder',
      icon: DsIcons.mail,
      label: 'Лист про оплату',
      hint: 'Ввічливе нагадування з сумою боргу',
      text:
          'Складіть цьому контрагентові короткий ввічливий лист із '
          'нагадуванням про оплату: сума боргу й документи, за якими він '
          'виник.',
    ),
  ],
  const HelperFunction.question('how', 'Як заповнити цю картку?'),
  const HelperFunction.question('use', 'Де ці дані потім потрібні?'),
];

List<HelperFunction> _ofReport({required bool data}) => [
  if (data) ...[
    conclusionFunction,
    const HelperFunction(
      id: 'compare',
      icon: DsIcons.compare,
      label: 'Порівняти з попереднім періодом',
      hint: 'Що зросло, що зменшилося',
      text:
          'Порівняйте цей звіт із таким самим за попередній період: що '
          'змінилося найбільше?',
    ),
  ],
  const HelperFunction.question('read', 'Як читати цей звіт?'),
  const HelperFunction.question('params', 'Як змінити його параметри?'),
];

/// Does [function]: asks its question, or puts its beginning into the field of
/// the panel.
void runHelperFunction(WidgetRef ref, HelperFunction function) {
  if (function.begins) {
    ref.read(helperBeginningProvider.notifier).put(function.text);
  } else {
    unawaited(ref.read(helperChatProvider.notifier).ask(function.text));
  }
}
