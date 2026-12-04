//! Skill rows for the browser. Pi owns skill discovery: every row here comes
//! from the `get_commands` answer. The protocol sends name, scope and the
//! resolved `SKILL.md` path but not the body, so this client reads no file.

/// One skill command pi reported (`source == "skill"`).
#[derive(Clone, Debug)]
pub(crate) struct SkillRef {
    pub name: String,
    pub path: String,
    pub scope: String,
}
