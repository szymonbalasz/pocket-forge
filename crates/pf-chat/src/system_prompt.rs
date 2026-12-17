//! The system prompt (PRM Appendix B, `PROMPT_CHAT_SYSTEM_V2` since #77) and the host note
//! (FR-PRM-44). Fixed in code and versioned (OQ-PRM-12).

/// The chat host of a turn (FR-PRM-43).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    /// Region edit (`rgn`).
    Rgn,
    /// New image (`gen`).
    Gen,
}

/// The version of the text below. Bump it when the wording changes.
pub const PROMPT_CHAT_SYSTEM_VERSION: u32 = 2;

/// Appendix B's common text and project paragraph, as macros so the constants below are built
/// from one copy of each.
macro_rules! common_v1 {
    () => {
        "You help a tabletop game master write a prompt for an image model. Each message may contain images, the model, its settings and the current prompt. Describe the desired result, not an instruction (\"a kitchen with a stone floor\", not \"add a kitchen\"). Keep within what the model and its settings can do. The listed helper texts, and the blend instruction when present, are appended automatically: do not repeat them. Put each suggested prompt in its own fenced block tagged `prompt`, at most three per reply. Keep the rest of the reply short. You cannot run jobs, see other files or change settings; the user decides what to send."
    };
}

macro_rules! project_v2 {
    () => {
        "The user works on one image over many edits. Each message starts with a [Project] block: the user's brief for the whole project, the full image's size, an overview image of the whole image, the region being edited and the edits already on the image, oldest first. Use them to keep each suggestion consistent with the rest of the image and with the plan. An [Earlier in this chat] block repeats earlier messages after a restart. When the user asks to record or change the plan, or when something decided here should guide later edits, propose the whole updated brief in one fenced block tagged `brief`, at most one per reply. The user decides whether to save it."
    };
}

/// Appendix B, common text (V1's, unchanged in V2).
pub const PROMPT_CHAT_SYSTEM_V1: &str = common_v1!();

/// Appendix B, project paragraph (#77, FR-PRM-56).
pub const PROJECT_V2: &str = project_v2!();

/// FR-PRM-56: the common text, then the project paragraph. The session's first host paragraph
/// follows (FR-PRM-44).
pub const PROMPT_CHAT_SYSTEM_V2: &str = concat!(common_v1!(), "\n\n", project_v2!());

/// Appendix B, Region edit paragraph.
pub const HOST_RGN_V1: &str = "The image shows the area being edited and its surroundings. The editable part is tinted magenta and outlined. Only that part will change, and it must blend into the rest.";

/// Appendix B, New image paragraph.
pub const HOST_GEN_V1: &str = "A new image will be generated from scratch. The first image, if marked as the structural sketch, fixes the layout. The other images are the reference images sent with the request.";

impl Host {
    /// The host's Appendix B paragraph.
    pub fn paragraph(self) -> &'static str {
        match self {
            Host::Rgn => HOST_RGN_V1,
            Host::Gen => HOST_GEN_V1,
        }
    }

    /// The name shown in the window and in the host note.
    pub fn label(self) -> &'static str {
        match self {
            Host::Rgn => "Region edit",
            Host::Gen => "New image",
        }
    }
}

/// The system prompt for a backend session whose first turn has `first_host` (FR-PRM-44,
/// FR-PRM-56): the common text, the project paragraph, then that host's paragraph.
pub fn system_prompt(first_host: Host) -> String {
    format!("{PROMPT_CHAT_SYSTEM_V2}\n\n{}", first_host.paragraph())
}

/// The one-line note prefixed to a user message whose host differs from the session's first.
pub fn host_note(host: Host) -> String {
    format!("[Now on: {}] {}", host.label(), host.paragraph())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FR-PRM-56: Appendix B v2 exactly (the doc's emphasis asterisks dropped, backticks kept,
    /// as in V1).
    #[test]
    fn fr_prm_56_system_prompt_v2_snapshot() {
        let expected = "You help a tabletop game master write a prompt for an image model. Each message may contain images, the model, its settings and the current prompt. Describe the desired result, not an instruction (\"a kitchen with a stone floor\", not \"add a kitchen\"). Keep within what the model and its settings can do. The listed helper texts, and the blend instruction when present, are appended automatically: do not repeat them. Put each suggested prompt in its own fenced block tagged `prompt`, at most three per reply. Keep the rest of the reply short. You cannot run jobs, see other files or change settings; the user decides what to send.\n\nThe user works on one image over many edits. Each message starts with a [Project] block: the user's brief for the whole project, the full image's size, an overview image of the whole image, the region being edited and the edits already on the image, oldest first. Use them to keep each suggestion consistent with the rest of the image and with the plan. An [Earlier in this chat] block repeats earlier messages after a restart. When the user asks to record or change the plan, or when something decided here should guide later edits, propose the whole updated brief in one fenced block tagged `brief`, at most one per reply. The user decides whether to save it.\n\nThe image shows the area being edited and its surroundings. The editable part is tinted magenta and outlined. Only that part will change, and it must blend into the rest.";
        assert_eq!(system_prompt(Host::Rgn), expected);
        assert_eq!(
            PROMPT_CHAT_SYSTEM_V2,
            format!("{PROMPT_CHAT_SYSTEM_V1}\n\n{PROJECT_V2}")
        );
        assert_eq!(PROMPT_CHAT_SYSTEM_VERSION, 2);
    }

    #[test]
    fn fr_prm_44_system_prompt_is_common_text_plus_first_host() {
        let rgn = system_prompt(Host::Rgn);
        assert!(rgn.starts_with(PROMPT_CHAT_SYSTEM_V2));
        assert!(rgn.ends_with(HOST_RGN_V1));
        assert!(!rgn.contains(HOST_GEN_V1));
        assert!(host_note(Host::Gen).starts_with("[Now on: New image] A new image"));
    }
}
