import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/open_target.dart';

/// Names a colleague could give an attachment or a document: the
/// metacharacters of `cmd`, quotes, spaces, Unicode, a path.
const hostileNames = [
  'a&calc&.pdf',
  'x^y%PATH%(1)|z<w>"q"\'r\'.pdf',
  'Акт & рахунок (копія) № 5.pdf',
  'договір 😀 ü.PDF',
  r'..\..\Windows\evil.pdf',
  '-rf .pdf',
];

void main() {
  group('the name of a temporary copy', () {
    test('is the id and the extension, whatever the name', () {
      const id = '0192f000-0000-7000-8000-00000000f001';
      for (final name in hostileNames) {
        expect(tempFileName(id, name), '$id.pdf', reason: name);
      }
    });

    test('keeps the original extension, normalized', () {
      expect(tempFileName('f1', 'Звіт.DOCX'), 'f1.docx');
      expect(tempFileName('f1', 'таблиця.x&l^s x'), 'f1.xlsx');
      expect(tempFileName('f1', 'без розширення'), 'f1');
      expect(tempFileName('f1', 'a.abcdefghijklmnop'), 'f1.abcdefghij');
    });

    test('an id with other characters keeps only letters, digits and -', () {
      expect(tempFileName('a&b|c/../d', 'x.pdf'), 'abcd.pdf');
      expect(tempFileName('&|', 'x.pdf'), 'file.pdf');
    });
  });

  group('the name of a saved file', () {
    test('is one component of a path', () {
      for (final name in [
        ...hostileNames,
        '../../.config/autostart/x.desktop',
        r'..\AppData\Roaming\x.bat',
        '/etc/x',
        r'C:\x.txt',
        'a:stream.txt',
      ]) {
        final safe = safeSaveName(name);
        expect(safe, isNot(matches(RegExp(r'[\\/:]'))), reason: name);
        expect(safe, isNot(startsWith('.')), reason: name);
      }
      expect(safeSaveName('..'), 'file');
      expect(safeSaveName(' '), 'file');
    });

    test('keeps an ordinary name', () {
      const name = 'Акт & рахунок (копія) № 5.pdf';
      expect(safeSaveName(name), name);
    });

    test('has no mark of the direction and no name of a device', () {
      expect(safeSaveName('Рахунок\u202efdp.exe'), 'Рахунок_fdp.exe');
      expect(safeSaveName('con.pdf'), '_con.pdf');
      expect(safeSaveName('contract.pdf'), 'contract.pdf');
    });
  });

  group('programs and scripts', () {
    test('are known by the extension, in any case and after the last dot', () {
      for (final name in [
        'setup.exe',
        'Рахунок.pdf.EXE',
        'run.bat',
        'run.cmd',
        'x.ps1',
        'x.vbs',
        'x.js',
        'x.jse',
        'x.wsf',
        'x.msi',
        'x.msp',
        'x.scr',
        'x.pif',
        'x.lnk',
        'x.hta',
        'x.cpl',
        'x.jar',
        'x.com',
        'x.sh',
        'x.command',
        'x.app',
        'x.desktop',
        'x.e xe',
      ]) {
        expect(isProgramFile(name), isTrue, reason: name);
      }
    });

    test('documents and scans are not programs', () {
      for (final name in [
        'Договір.pdf',
        'Звіт.docx',
        'Таблиця.xlsx',
        'скан.tiff',
        'exe',
        'підпис.p7s',
      ]) {
        expect(isProgramFile(name), isFalse, reason: name);
      }
    });
  });

  group('external addresses', () {
    test('a page or a letter opens', () {
      expect(
        isOpenableUrl('https://zakon.rada.gov.ua/laws/show/2755-17'),
        isTrue,
      );
      expect(isOpenableUrl('http://localhost:8080/help'), isTrue);
      expect(isOpenableUrl('mailto:support@example.com'), isTrue);
    });

    test('another scheme does not', () {
      for (final url in [
        'javascript:alert(1)',
        'file:///C:/Windows/System32/calc.exe',
        r'C:\Windows\System32\calc.exe',
        'ms-msdt:/id PCWDiagnostic',
        'search-ms:query=x',
        'https:',
        'calc.exe & echo',
        '',
      ]) {
        expect(isOpenableUrl(url), isFalse, reason: url);
      }
    });
  });

  group('the name of a print form on the disk', () {
    test('keeps letters, digits, spaces and . - _ №', () {
      expect(
        safePrintFileName('Видаткова накладна № 12 від 05.03.2026.pdf'),
        'Видаткова накладна № 12 від 05.03.2026.pdf',
      );
    });

    test('turns every other character into _', () {
      for (final name in hostileNames) {
        final safe = safePrintFileName(name);
        expect(
          safe,
          matches(
            RegExp(r'^[\p{L}\p{N}_№][\p{L}\p{N} ._№-]*\.pdf$', unicode: true),
          ),
          reason: name,
        );
      }
      expect(safePrintFileName('a&calc&.pdf'), 'a_calc_.pdf');
      expect(safePrintFileName('&&&'), '___.pdf');
      expect(safePrintFileName(''), 'print.pdf');
    });
  });
}
