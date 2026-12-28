// The panel of the web client, by its source: a test runs on the VM, which has
// no DOM.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

void main() {
  final source = File('lib/features/support_desk/desk_panel_web.dart')
      .readAsStringSync();

  test('the frame is bound by the sandbox before it has an address', () {
    final frame = source.indexOf('web.HTMLIFrameElement()');
    final sandbox = source.indexOf("setAttribute('sandbox', supportSandbox)");
    expect(frame, isNonNegative);
    expect(sandbox, greaterThan(frame));
    expect(source.indexOf('..src = address'), greaterThan(sandbox));
  });

  // A tab with the address signed for the person stays in the history of the
  // browser, and the signature has no term.
  test('the signed address goes into the frame and nowhere else', () {
    expect(source, isNot(contains('window.open')));
    expect(RegExp(r'= address\b').allMatches(source), hasLength(1));
    // The only link is that of the words of a silent page, whose address
    // `SupportDesk` takes from the server, with no signature (desk_test.dart).
    expect('HTMLAnchorElement()'.allMatches(source), hasLength(1));
    expect('..href ='.allMatches(source), hasLength(1));
    expect(source, contains(r"..href = '$page'"));
  });

  test('a silent page is told of in a live region that is there from the '
      'start', () {
    final status = source.indexOf("setAttribute('role', 'status')");
    expect(status, isNonNegative);
    expect(status, lessThan(source.indexOf('void warn(Uri page')));
  });

  test(
    'words stand instead of the page, not over it: a page of the support that '
    'reports an error has its own',
    () {
      for (final name in ['void wait()', 'void warn(Uri page']) {
        final body = source.substring(source.indexOf(name));
        final end = body.indexOf('\n  }\n');
        expect(
          body.substring(0, end),
          contains('classList.add(_covered)'),
          reason: name,
        );
      }
      expect(
        source,
        contains(r'#$_id.$_covered iframe { visibility: hidden; }'),
      );
    },
  );

  test('only the page in the frame is heard', () {
    final hears = source.indexOf('_onPageMessage?.call(');
    final origin = source.indexOf('event.origin != _origin');
    final from = source.indexOf('strictEquals(_frame?.contentWindow)');
    expect(origin, isNonNegative);
    expect(from, greaterThan(origin));
    expect(hears, greaterThan(from));
  });

  test('the program writes to the page only, never to any origin', () {
    expect(source, contains('postMessage('));
    expect(source, isNot(contains("'*'")));
  });
}
