// The entry point of the harnesses from `pumpApp`: `app.screen`,
// `app.harness(kind)` and the generic screens by name.
import '../support/test_app.dart';
import '../shell/app_shell/app_shell_harness.dart';
import '../features/catalogs/catalog_item_page/catalog_item_page_harness.dart';
import '../features/catalogs/catalog_list_page/catalog_list_page_harness.dart';
import '../features/documents/document_form_page/document_form_page_harness.dart';
import '../features/documents/document_journal_page/document_journal_page_harness.dart';
import '../features/auth/login_by_name/login_by_name_harness.dart';
import '../features/auth/login_page/login_page_harness.dart';
import '../features/sections/processor_page/processor_page_harness.dart';
import '../features/reports/report_viewer_page/report_viewer_page_harness.dart';
import 'core.dart';

extension TestAppHarnesses on TestApp {
  /// The whole screen (dialogs, menus and snack bars are there).
  ScreenHarness get screen => ScreenHarness(tester);

  /// The first [kind] on the screen: `app.harness(InvoicePageHarness.kind)`.
  T harness<T extends Harness>(HarnessKind<T> kind) => screen.first(kind);

  AppShellHarness get shell => harness(AppShellHarness.kind);
  DocumentFormHarness get documentForm => harness(DocumentFormHarness.kind);
  DocumentJournalHarness get journal => harness(DocumentJournalHarness.kind);
  CatalogListHarness get catalogList => harness(CatalogListHarness.kind);
  CatalogItemHarness get catalogItem => harness(CatalogItemHarness.kind);
  ReportViewerHarness get report => harness(ReportViewerHarness.kind);
  ProcessorHarness get processor => harness(ProcessorHarness.kind);
  LoginHarness get login => harness(LoginHarness.kind);

  /// The login screen of a server that lists no databases before the login.
  LoginByNameHarness get loginByName => harness(LoginByNameHarness.kind);
}
