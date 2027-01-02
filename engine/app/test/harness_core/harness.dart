/// The harness library of the widget tests (`test/harness_core/README.md`):
/// tests talk to the UI only through these.
///
/// * this folder: the base [Harness], [HarnessKind], [ScreenHarness],
///   [WidgetHarness], the keyboard and the matchers;
/// * the shared component harnesses, each next to the tests of its component in
///   the folder that mirrors `lib/` (`test/core/ui/…`, `test/shell/…`,
///   `test/features/<feature>/<page>/…`).
library;

export '../core/ui/actions/action_buttons/action_buttons_harness.dart';
export '../core/ui/actions/action_menu/action_menu_harness.dart';
export '../core/ui/actions/action_target/action_target_harness.dart';
export '../core/ui/actions/entry_menu_button/entry_menu_button_harness.dart';
export '../core/ui/actions/action_host/action_host_harness.dart'
    show ActionHostHarness;
export '../core/ui/app_dialog/app_dialog_harness.dart';
export '../core/ui/async_view/async_view_harness.dart';
export '../core/ui/date_picker/date_picker_harness.dart';
export '../core/ui/dense_table/dense_table_harness.dart';
export '../core/ui/ds/ds_harness.dart';
export '../core/ui/error_view/error_view_harness.dart';
export '../core/ui/fields/field_editor/field_harness.dart';
export '../core/ui/form_builder/form_builder_harness.dart';
export '../core/ui/form_dialog/form_dialog_harness.dart';
export '../core/ui/form_error_note/form_error_note_harness.dart';
export '../core/ui/input_mode/input_mode_harness.dart';
export '../core/ui/list_builder/list_builder_harness.dart'
    show ListBuilderHarness;
export '../core/ui/matrix_grid/matrix_grid_harness.dart';
export '../core/ui/actions/page_back_keys/page_back_keys_harness.dart';
export '../core/ui/page_frame/page_frame_harness.dart';
export '../core/ui/pickers/picker_dialog_harness.dart';
export '../core/ui/split_pane/split_pane_harness.dart';
export '../core/ui/window_frame/window_frame_harness.dart';
export '../shell/app_shell/app_shell_harness.dart';
export '../shell/app_shell/client_update_banner/client_update_banner_harness.dart';
export '../shell/app_shell/demo_fill_banner/demo_fill_banner_harness.dart';
export '../shell/app_shell/no_roles_banner/no_roles_banner_harness.dart';
export '../shell/app_shell/command_palette/command_palette_harness.dart';
export '../shell/app_shell/phone_bar/phone_bar_harness.dart';
export '../shell/app_shell/section_tiles/section_tiles_harness.dart';
export '../shell/app_shell/shell_dock_area/shell_dock_area_harness.dart';
export '../shell/app_shell/shell_drawer/shell_drawer_harness.dart';
export '../shell/app_shell/side_navigation/side_navigation_harness.dart';
export '../shell/app_shell/top_bar/about_dialog/about_dialog_harness.dart';
export '../shell/app_shell/top_bar/top_bar_harness.dart';
export '../shell/app_shell/top_bar/update_mark/update_mark_harness.dart';
export '../shell/server_settings_card/server_settings_card_harness.dart';
export '../features/catalogs/catalog_item_dialog/catalog_item_dialog_harness.dart';
export '../features/catalogs/catalog_item_page/catalog_item_page_harness.dart';
export '../features/catalogs/catalog_list_page/catalog_list_page_harness.dart';
export '../features/documents/document_form_page/document_form_page_harness.dart';
export '../features/documents/document_form_page/document_panels/document_panels_harness.dart';
export '../features/documents/document_journal_page/document_journal_page_harness.dart';
export '../features/auth/login_page/login_page_harness.dart';
export '../features/auth/password_dialog/password_dialog_harness.dart';
export '../features/program_updates/consent_page/consent_page_harness.dart';
export '../features/program_updates/update_notice/update_notice_harness.dart';
export '../features/sections/processor_page/processor_page_harness.dart';
export '../features/reports/report_table_harness.dart';
export '../features/reports/report_viewer_page/report_viewer_page_harness.dart';
export '../features/documents/table_section_grid_harness.dart';
export 'builds.dart';
export 'clipping.dart';
export 'core.dart';
export 'keyboard.dart';
export 'matchers.dart';
export 'test_app_harness.dart';
export 'window_size.dart';
