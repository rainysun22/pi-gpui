//! Skill rows for the browser. Pi owns skill discovery: every row here comes
//! from the `get_commands` answer, and the body is the markdown file that
//! answer points at. Nothing in this module walks a directory or reads pi's
//! configuration.

/// One skill command pi reported (`source == "skill"`).
#[derive(Clone, Debug)]
pub(crate) struct SkillRef {
    pub name: String,
    pub path: String,
    pub scope: String,
}

/// Drop the YAML frontmatter block so the markdown body starts with its heading.
pub(crate) fn strip_frontmatter(text: &str) -> String {
    let rest = text.trim_start();
    let Some(body) = rest.strip_prefix("---") else {
        return rest.to_string();
    };
    let mut offset = 0usize;
    for line in body.split_inclusive(char::from(10)) {
        offset += line.len();
        if line.trim() == "---" {
            return body[offset..].trim_start().to_string();
        }
    }
    rest.to_string()
}

/// Body of a skill's `SKILL.md`. `path` is the `sourceInfo.path` pi reported,
/// so this only renders a resource pi already identified — it is not discovery.
pub(crate) fn skill_doc(path: &str) -> String {
    match std::fs::read_to_string(path) {
        Ok(text) if !text.trim().is_empty() => strip_frontmatter(&text),
        Ok(_) => format!("{path} is empty."),
        Err(error) => format!("Could not read {path}: {error}"),
    }
}
