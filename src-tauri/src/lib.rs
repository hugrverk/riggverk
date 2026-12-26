mod agent_discovery;
mod agent_skill_targets;
mod agent_targets;
mod answer_style;
mod app_data_migration;
mod app_menu;
mod app_update;
mod apply_progress;
mod artifact_registry;
mod claude_settings;
mod cli;
mod codex_config_keep;
mod commands;
mod comment_policy;
mod config_preferences;
mod cursor_profile_ops;
mod cursor_profile_paths;
mod decision_style;
mod disabled_skills;
mod earlier_playwright_config;
mod earlier_playwright_config_contract;
mod env_overrides;
mod executable_resolver;
mod file_conflicts;
mod harness_versions;
mod import_origin_contract;
mod installation_status;
mod jsonc;
mod kept_files;
mod light_harness;
mod light_mcp;
mod managed_bootstrap;
mod managed_state;
mod mutation_lock;
mod navigation_guard;
mod opencode_precedence;
mod opencode_review;
mod opencode_tui;
mod own_rules;
mod pack_routing;
mod path_safety;
mod path_utils;
mod platform_paths;
mod preferred_pack_skills;
mod rules_block;
mod rules_convert;
mod rules_diff;
mod rules_preferences;
mod safe_filesystem;
mod settings;
mod setup_fingerprint;
mod setup_lifecycle;
mod setup_mutation_guard;
mod setup_roots;
mod setup_transaction;
mod shell_runtime;
mod shipped_digests;
mod skill_definitions;
mod skill_discovery;
mod skill_health;
mod skill_loads;
mod skill_roots;
mod skill_security;
mod skill_sources;
#[cfg(test)]
mod skills_install;
mod stable_digest;
mod state_json;
mod window_placement;
mod workspace_layout;

#[cfg(test)]
mod answer_style_contract;
#[cfg(test)]
mod app_data_migration_contract;
#[cfg(test)]
mod claude_settings_contract;
#[cfg(test)]
mod codex_config_keep_contract;
#[cfg(test)]
mod comment_policy_contract;
#[cfg(test)]
mod decision_style_contract;
#[cfg(test)]
mod disabled_skills_contract;
#[cfg(test)]
mod file_conflicts_contract;
#[cfg(test)]
mod health_bundle_contract;
#[cfg(test)]
mod identity_contract;
#[cfg(test)]
mod legacy_layout_contract;
#[cfg(test)]
mod library_scope_contract;
#[cfg(test)]
mod light_harness_contract;
#[cfg(test)]
mod managed_reconciliation_contract;
#[cfg(test)]
mod opencode_model_override_contract;
#[cfg(test)]
mod opencode_precedence_contract;
#[cfg(test)]
mod opencode_tui_contract;
#[cfg(test)]
mod opencode_xdg_contract;
#[cfg(test)]
mod own_rules_contract;
#[cfg(test)]
mod pack_routing_contract;
#[cfg(test)]
mod rules_block_contract;
#[cfg(test)]
mod shipped_ownership_contract;
#[cfg(test)]
mod skill_files_contract;
#[cfg(test)]
mod skill_folders_contract;
#[cfg(test)]
mod skill_import_contract;
#[cfg(test)]
mod skill_packs_contract;
#[cfg(test)]
mod smoke_runtime;
#[cfg(test)]
mod test_env;
#[cfg(test)]
mod workspace_cleanup_contract;

use app_update::{check_app_update, get_app_update_info, install_app_update};
use commands::{
    apply_codex_config_defaults, apply_rules_conversion, apply_setup, apply_take_bundled,
    apply_uninstall, create_doc, get_agent_targets, get_answer_style, get_backup_details,
    get_claude_runtime_health, get_codex_runtime_health, get_comment_policy,
    get_cursor_profile_health, get_decision_style, get_effective_skill_loads,
    get_installation_overview, get_installation_status, get_light_runtime_health,
    get_opencode_runtime_health, get_own_rules, get_project_health, get_security_posture,
    get_security_posture_overview, get_settings, get_workspace_diagnostics, list_agent_metadata,
    list_available_opencode_models, list_backups, list_docs, list_opencode_config_editor_sources,
    list_rules_files, list_setup_history, list_skill_choices, list_skills, open_backups_folder,
    open_default_workspace_folder, open_doc, open_rules_file, preview_codex_config_defaults,
    preview_file_diff, preview_rules_conversion, preview_rules_diff, preview_setup,
    preview_take_bundled, preview_uninstall, read_agent_source, read_agent_template,
    read_config_template, read_doc, read_opencode_config_source, read_opencode_model_selection,
    read_rules_file, read_skill, reset_active_workspace_path, reset_opencode_model_selection,
    rollback_setup_transaction, save_doc, save_rules_refinements, set_answer_style,
    set_bundled_selection, set_codex_config_kept, set_comment_policy, set_decision_style,
    set_files_kept, set_own_rules, set_rules_user_managed, set_skills_enabled,
    update_opencode_model_selection, update_settings,
};
use commands::{
    commit_skill_import, copy_skill_to_pack, forget_pack, get_skill_security, list_pack_skills,
    prefer_pack_skill, preview_github_skill_import, preview_skill_import, remove_imported_skill,
    save_pack_skill, set_imported_skill_routing, undo_last_import,
};
use skill_definitions::{
    apply_skill_definitions, get_skill_definitions, preview_skill_definitions,
};
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    executable_resolver::extend_path_with_tool_dirs();
    let context = tauri::generate_context!();
    if let Some(code) = cli::run(std::env::args_os().skip(1), &context) {
        std::process::exit(code);
    }
    let dev_url = context.config().build.dev_url.clone();
    // The updater plugin exists only in a build whose config turns updates on (see app_update); otherwise the app
    // has no updater and makes no network request.
    let builder = if app_update::configured(context.config()) {
        tauri::Builder::default().plugin(app_update::plugin())
    } else {
        tauri::Builder::default()
    };
    // Restores the main window's size, position and maximized state when it is created (hidden); setup shows it.
    // Its own setup reads `.window-state.json` before the app data move below. No build before the plugin wrote
    // that file, so the move can never bring one in, and the read creates nothing. Left out while the app data
    // folder is not the user's own (see `window_placement::plugin`).
    let builder = match window_placement::plugin() {
        Some(plugin) => builder.plugin(plugin),
        None => builder,
    };
    builder
        .plugin(navigation_guard::plugin(dev_url))
        .manage(app_update::UpdateState::default())
        // Quit (Cmd+Q) closes the window so the close guard can ask about unsaved work first; see app_menu.
        .menu(app_menu::build)
        .on_menu_event(app_menu::on_event)
        .setup(|app| {
            // First: nothing may read or write the data directory before this.
            app_data_migration::run_at_startup()?;
            let bundled = app
                .path()
                .resolve("default-workspace", tauri::path::BaseDirectory::Resource)
                .map_err(|e| format!("resolve bundled workspace: {e}"))?;
            setup_roots::initialize(bundled)?;
            skill_definitions::initialize(app.handle());
            // The normal settings UI reports an unwritable profile. Keep the app usable for recovery.
            if settings::initialize_skill_profile().is_err() {
                eprintln!("Could not initialize the Standard skill selection. Check your settings before installing.");
            }
            apply_progress::install(app.handle().clone());
            window_placement::place_and_show(app);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_workspace_diagnostics,
            open_default_workspace_folder,
            reset_active_workspace_path,
            get_claude_runtime_health,
            get_codex_runtime_health,
            get_cursor_profile_health,
            get_light_runtime_health,
            list_skills,
            list_skill_choices,
            set_bundled_selection,
            set_skills_enabled,
            get_comment_policy,
            set_comment_policy,
            get_answer_style,
            set_answer_style,
            get_decision_style,
            set_decision_style,
            get_own_rules,
            set_own_rules,
            get_installation_status,
            get_installation_overview,
            get_effective_skill_loads,
            get_project_health,
            read_skill,
            list_docs,
            read_doc,
            save_doc,
            create_doc,
            open_doc,
            list_rules_files,
            read_rules_file,
            save_rules_refinements,
            open_rules_file,
            read_agent_template,
            read_config_template,
            list_available_opencode_models,
            read_opencode_config_source,
            list_opencode_config_editor_sources,
            list_agent_metadata,
            read_opencode_model_selection,
            update_opencode_model_selection,
            reset_opencode_model_selection,
            read_agent_source,
            get_settings,
            update_settings,
            get_agent_targets,
            list_backups,
            list_setup_history,
            open_backups_folder,
            get_backup_details,
            get_opencode_runtime_health,
            preview_setup,
            apply_setup,
            preview_uninstall,
            apply_uninstall,
            rollback_setup_transaction,
            preview_rules_diff,
            preview_rules_conversion,
            apply_rules_conversion,
            set_rules_user_managed,
            set_codex_config_kept,
            preview_codex_config_defaults,
            apply_codex_config_defaults,
            preview_file_diff,
            set_files_kept,
            preview_take_bundled,
            apply_take_bundled,
            get_security_posture,
            get_security_posture_overview,
            list_pack_skills,
            forget_pack,
            prefer_pack_skill,
            copy_skill_to_pack,
            get_skill_definitions,
            preview_skill_definitions,
            apply_skill_definitions,
            get_skill_security,
            preview_github_skill_import,
            preview_skill_import,
            commit_skill_import,
            remove_imported_skill,
            set_imported_skill_routing,
            undo_last_import,
            save_pack_skill,
            get_app_update_info,
            check_app_update,
            install_app_update,
        ])
        .build(context)
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { code, api, .. } = event {
                let open_windows = app.webview_windows().len();
                if should_route_exit_through_window(code, open_windows) {
                    // Cmd+Q and the like: let the window's own close request run, so the UI can ask about unsaved
                    // work. When it allows the close, the window is destroyed and the app exits as the last window.
                    api.prevent_exit();
                    if let Some(window) = app.get_webview_window("main") {
                        if window.close().is_err() {
                            app.exit(0);
                        }
                    }
                }
            }
        });
}

/// Whether an exit request is the user quitting while a window is still open. Programmatic exits carry a code and
/// must go through; so must the request that follows the last window being destroyed (no window left to ask).
fn should_route_exit_through_window(code: Option<i32>, open_windows: usize) -> bool {
    code.is_none() && open_windows > 0
}

#[cfg(test)]
mod exit_routing_tests {
    use super::should_route_exit_through_window;

    #[test]
    fn a_user_quit_with_a_window_open_goes_through_the_window() {
        assert!(should_route_exit_through_window(None, 1));
    }

    #[test]
    fn programmatic_exits_and_restarts_are_never_intercepted() {
        assert!(!should_route_exit_through_window(Some(0), 1));
        assert!(!should_route_exit_through_window(Some(i32::MAX), 1));
    }

    #[test]
    fn the_exit_after_the_last_window_is_destroyed_goes_through() {
        assert!(!should_route_exit_through_window(None, 0));
    }
}
