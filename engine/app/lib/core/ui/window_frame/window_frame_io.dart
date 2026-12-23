import 'package:flutter/painting.dart';

/// The desktop build: the window of the system has no cut-out to keep away
/// from. Returns the function that stops watching.
void Function() watchSafeArea(void Function(EdgeInsets insets) onChange) {
  onChange(EdgeInsets.zero);
  return () {};
}

/// The desktop build: the system draws the title bar of the window.
void setWindowColor(Color color) {}
