import '../../core/modules/slot.dart';
import 'bug_report_context.dart';

/// What modules add to a problem report: a part of `context` with its lines of
/// «Що буде надіслано»; for instance, the SaaS edition's assistant reports how
/// it worked in the conversation open in its panel. A module contributes
/// `bugReportSections.add(…)` from its `<x>_contributions.dart`; the report
/// imports no module.
const bugReportSections = Slot<BugReportSectionSource>('bugReport.sections');
