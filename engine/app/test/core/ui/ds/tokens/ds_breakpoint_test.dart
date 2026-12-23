// The widths of a phone and a narrow tablet: the window size classes of
// Material 3 and the sizes of real phones and tablets.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';

void main() {
  test('a phone is narrower than 600, a narrow tablet than 840', () {
    expect(DsBreakpoint.phone, 600);
    expect(DsBreakpoint.narrowTablet, 840);
    expect(DsBreakpoint.isPhone(599.9), isTrue);
    expect(DsBreakpoint.isPhone(600), isFalse);
    expect(DsBreakpoint.isNarrow(600), isTrue);
    expect(DsBreakpoint.isNarrow(839.9), isTrue);
    expect(DsBreakpoint.isNarrow(840), isFalse);
  });

  test('the sizes of the checks fall into their classes', () {
    expect(DsBreakpoint.isPhone(WindowSize.phone.width), isTrue);
    // A phone held landscape is as wide as a tablet, but low.
    expect(DsBreakpoint.isNarrow(WindowSize.phoneLandscape.width), isFalse);
    expect(DsBreakpoint.isPhone(WindowSize.tablet.width), isFalse);
    expect(DsBreakpoint.isNarrow(WindowSize.tablet.width), isTrue);
    expect(DsBreakpoint.isNarrow(WindowSize.tabletLandscape.width), isFalse);
  });
}
