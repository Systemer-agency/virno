import 'package:flutter/widgets.dart';

/// A part of a page that must stay in sight, such as the total of a document or
/// of a table (`GridFooter`): a button that floats over the page
/// (`HelperCorner`) steps aside from it, as it does from a button of the page.
///
/// That button looks at a few points under it, not at every pixel: give this the
/// whole end of a line, not one short word.
class KeepClear extends StatelessWidget {
  const KeepClear({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => MetaData(
    metaData: this,
    behavior: HitTestBehavior.translucent,
    child: child,
  );
}
