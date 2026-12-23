//! Every core command, classified for agents (FR-MCP-10, Appendix A). A command in no list fails
//! the test below, so a new core command can't slip through unclassified. Lists name commands
//! exactly; names a later slice adds to the core (`rgn_confirm_*`, `project_show_*`,
//! `mcp_image_get`) are listed already.

/// Commands some tool runs (Appendix A, plus R121: `project_get` also reads `rgn_iterations_list`).
pub const EXPOSED: &[&str] = &[
    "app_info",
    "provider_status",
    "provider_balance",
    "rgn_spend_get",
    "project_get",
    "library_list_projects",
    "project_show_request",
    "gen_project_suggest_name",
    "gen_project_create",
    "project_create",
    "project_folder_list",
    "project_folder_add",
    "project_list_revisions",
    "rgn_iterations_list",
    "provider_list_models",
    "provider_get_capabilities",
    "prm_helpers_list",
    "ref_list_packs",
    "ref_resolve",
    "gen_size_fit",
    "gen_controls_evaluate",
    "prm_compose_preview",
    "gen_job_estimate",
    "gen_job_submit",
    "rgn_confirm_request",
    "rgn_region_fit",
    "rgn_controls_evaluate",
    "rgn_job_estimate",
    "rgn_job_submit",
    "rgn_job_cancel",
    "mcp_image_get",
    "rgn_candidate_star",
    "rgn_candidate_discard",
    "rgn_candidate_accept",
    "gen_candidate_pick",
    "export_plan",
    "export_start",
    "export_file",
];

/// Commands no tool may reach (Appendix A "Never exposed").
pub const NEVER: &[&str] = &[
    // Credentials and provider settings stay with the owner (#14, ADR 0001).
    "provider_credentials_set",
    "provider_credentials_clear",
    "provider_settings_set",
    "provider_test_connection",
    // Settings are the owner's (FR-MCP-13).
    "rgn_spend_set",
    "rgn_blend_instruction_set",
    "prm_helpers_save",
    "prm_helpers_reset",
    "pre_save",
    "pre_delete",
    "pre_set_last",
    "export_set_settings",
    "export_save_default",
    "library_set_roots",
    "mcp_settings_set",
    // Window-owned state (OQ-MCP-10, 11, 16; FR-MCP-26).
    "project_open",
    "project_close",
    "project_put_draft",
    "project_save_revision",
    "project_restore_revision",
    "edt_mask_submit",
    // The window's answers: an agent must never approve its own spend (FR-MCP-40).
    "rgn_confirm_answer",
    "project_show_answer",
    "mcp_settings_get",
    // Destructive or bulk (§3.5).
    "project_delete",
    "project_rename",
    "library_trash_list",
    "library_trash_restore",
    "project_trash_list",
    "project_trash_restore",
    "ref_pack_create",
    "ref_pack_rename",
    "ref_pack_update",
    "ref_pack_add_images",
    "ref_pack_remove_images",
    "ref_pack_delete",
    "ref_trash_list",
    "ref_trash_restore",
    "rgn_iteration_discard_all",
    "rgn_iteration_discard_all_undo",
    "rgn_job_discard_rest",
    "project_resolve_conflict",
    // The prompt chat is the app's own AI (#58).
    "prm_chat_status",
    "prm_chat_consent",
    "prm_chat_settings_put",
    "prm_chat_logout",
    "prm_chat_session_end",
    "prm_chat_thread_get",
    "prm_chat_send",
    "prm_chat_cancel",
    "prm_chat_insert",
    "prm_chat_preview",
    "prm_chat_thread_new",
    "prm_chat_threads_list",
    "prm_chat_thread_read",
    "prm_chat_thread_continue",
    "prm_brief_get",
    "prm_brief_put",
    "prm_chat_brief_accept",
    "prm_context_publish",
    "prm_context_clear",
    // The log and the diagnostics are the owner's (FR-UPD-32).
    "diag_ui_error",
    "diag_report",
    "diag_open_logs",
    // Test seams.
    "provider_fake_set_case",
    "prm_chat_fake_set_case",
];

/// Commands no v1 tool uses (Appendix A "Not in v1"). Tools for them may come later.
pub const NOT_IN_V1: &[&str] = &[
    "library_get_config",
    "edt_image_open",
    "edt_tiles_open",
    "provider_settings_get",
    "project_create_cancel",
    "project_create_from_clipboard",
    "project_relink_original",
    "project_prefetch_original",
    "rgn_job_retry_draft",
    "rgn_job_dismiss",
    "rgn_candidate_preview",
    "rgn_patch_retune",
    "ref_pack_get",
    "project_disk_usage",
    "project_conflict_get",
    "export_get_settings",
    "export_cancel",
    "edt_mask_read",
    "rgn_blend_instruction_get",
    "gen_job_retry_draft",
    "gen_candidate_preview",
    "rgn_job_fetch_again",
    "project_base_from_file",
    "reveal_in_explorer",
    // Read only; `presets_list` and `preset_resolve` will run them (FR-PRE-25).
    "pre_list",
    "pre_resolve",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn fr_mcp_10_every_registry_command_is_classified_once() {
        let lists = [
            ("exposed", EXPOSED),
            ("never", NEVER),
            ("not in v1", NOT_IN_V1),
        ];
        let mut unclassified = Vec::new();
        for (name, _) in pf_core::commands::REGISTRY {
            let hits: Vec<_> = lists
                .iter()
                .filter(|(_, l)| l.contains(name))
                .map(|(n, _)| *n)
                .collect();
            match hits.len() {
                0 => unclassified.push(*name),
                1 => {}
                _ => panic!("{name} is in more than one list: {hits:?}"),
            }
        }
        assert!(
            unclassified.is_empty(),
            "classify these in crates/pf-mcp/src/classify.rs: {unclassified:?}"
        );
        let all: Vec<_> = lists.iter().flat_map(|(_, l)| l.iter()).collect();
        let unique: BTreeSet<_> = all.iter().collect();
        assert_eq!(all.len(), unique.len(), "a name is listed twice");
    }

    #[test]
    fn fr_mcp_10_no_tool_maps_to_a_never_command() {
        for tool in crate::tools::all() {
            for cmd in tool.commands {
                assert!(
                    !NEVER.contains(cmd),
                    "{} maps to never command {cmd}",
                    tool.name
                );
                assert!(
                    EXPOSED.contains(cmd),
                    "{} maps to unexposed {cmd}",
                    tool.name
                );
            }
        }
    }
}
