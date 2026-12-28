// The links in the answers of the helper: `virno:<screen>?…` opens a screen of
// the program, and nothing else in an answer is a link or a picture.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/target.dart';
import 'package:oblik/features/helper/helper_links.dart';

void main() {
  Map<String, Object?>? json(String href) => helperTarget(href)?.toJson();

  test('a link names a screen by its kind and fields', () {
    expect(json('virno:document?id=0192f000-0000-7000-8000-000000000001'), {
      'kind': 'DOCUMENT',
      'id': '0192f000-0000-7000-8000-000000000001',
    });
    final page = helperTarget('virno:help-page?page=payroll&anchor=avans');
    expect(page, isA<HelpPageTarget>());
    expect((page! as HelpPageTarget).anchor, 'avans');
  });

  test(
    'a report: its parameters go to it, and its figures are shown at once',
    () {
      final target =
          helperTarget(
                'virno:report?code=trial_balance&from=2026-03-01&to=2026-03-31',
              )!
              as ReportTarget;
      expect(target.code, 'trial_balance');
      expect(target.params, {'from': '2026-03-01', 'to': '2026-03-31'});
      expect(target.run, isTrue);
    },
  );

  test('what is not a screen is not a link', () {
    for (final href in [
      null,
      '',
      'https://example.com/?data=96000',
      'javascript:alert(1)',
      'virno:',
      'virno:nowhere?id=1',
      'virno:document',
      'virno:document?id=%FF',
      '//example.com',
    ]) {
      expect(helperTarget(href), isNull, reason: '$href');
    }
  });

  test('an answer keeps the links to screens; a picture and a link elsewhere '
      'become their words', () {
    expect(
      helperMarkdown(
        'Відкрийте [оборотно-сальдову](virno:report?code=trial_balance), '
        'не [сайт](https://example.com/?s=96000). '
        '![діаграма](https://example.com/a.png?s=1)',
      ),
      'Відкрийте [оборотно-сальдову](virno:report?code=trial_balance), '
      'не сайт. діаграма',
    );
  });

  group('the next steps', () {
    test('lines with virno:ask become buttons and leave the answer', () {
      final (:text, :next) = helperNextSteps(
        'Борг — 96 000,00 грн.\n\n'
        '[Які з боргів прострочені?](virno:ask)\n'
        '- [Скласти **лист** боржникові](virno:ask?x=1)\n',
      );
      expect(text, 'Борг — 96 000,00 грн.');
      expect(next, ['Які з боргів прострочені?', 'Скласти лист боржникові']);
    });

    test('at most three, each once and not longer than a button', () {
      final (:text, :next) = helperNextSteps(
        [
          'Готово.',
          for (final q in ['А?', 'А?', 'Б' * 90, 'В?', 'Г?', 'Ґ?'])
            '[$q](virno:ask)',
        ].join('\n'),
      );
      expect(text, 'Готово.');
      expect(next, ['А?', 'В?', 'Г?']);
    });

    test('in the middle of a sentence it is its words; an answer without steps '
        'stays as it is', () {
      expect(
        helperNextSteps('Спитайте [про борги](virno:ask) або далі.').text,
        'Спитайте про борги або далі.',
      );
      const plain = 'Див. [звіт](virno:report?code=trial_balance).';
      expect(helperNextSteps(plain).text, plain);
      expect(helperNextSteps(plain).next, isEmpty);
    });

    test('an answer of nothing but steps keeps its words', () {
      const steps = '[Що далі?](virno:ask)';
      final (:text, :next) = helperNextSteps(steps);
      expect(helperMarkdown(text), 'Що далі?');
      expect(next, isEmpty);
    });
  });
}
