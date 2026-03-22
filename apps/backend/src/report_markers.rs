use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    ExecutiveSummary,
    TasksCompleted,
    TasksInProgress,
    TasksBlocked,
    Themes,
    IntuitiveInsights,
    Frustrations,
    Bottlenecks,
    Inefficiencies,
    AbandonedThreads,
    Rework,
    Highlights,
    EvidenceIndex,
}

impl Section {
    pub fn name(&self) -> &'static str {
        match self {
            Section::ExecutiveSummary => "ExecutiveSummary",
            Section::TasksCompleted => "TasksCompleted",
            Section::TasksInProgress => "TasksInProgress",
            Section::TasksBlocked => "TasksBlocked",
            Section::Themes => "Themes",
            Section::IntuitiveInsights => "IntuitiveInsights",
            Section::Frustrations => "Frustrations",
            Section::Bottlenecks => "Bottlenecks",
            Section::Inefficiencies => "Inefficiencies",
            Section::AbandonedThreads => "AbandonedThreads",
            Section::Rework => "Rework",
            Section::Highlights => "Highlights",
            Section::EvidenceIndex => "EvidenceIndex",
        }
    }
}

pub const REQUIRED_SECTIONS: &[Section] = &[
    Section::ExecutiveSummary,
    Section::TasksCompleted,
    Section::TasksInProgress,
    Section::TasksBlocked,
    Section::Themes,
    Section::IntuitiveInsights,
    Section::Frustrations,
    Section::Bottlenecks,
    Section::Inefficiencies,
    Section::AbandonedThreads,
    Section::Rework,
    Section::Highlights,
    Section::EvidenceIndex,
];

pub fn begin_marker(section: Section) -> String {
    format!("<!-- LLM:{} BEGIN -->", section.name())
}

pub fn end_marker(section: Section) -> String {
    format!("<!-- LLM:{} END -->", section.name())
}

#[derive(Debug, Clone)]
pub struct SectionSlice {
    pub begin_idx: usize,
    pub end_idx: usize,
    pub content_begin_idx: usize,
    pub content_end_idx: usize,
}

pub fn find_section(markdown: &str, section: Section) -> Option<SectionSlice> {
    let begin = begin_marker(section);
    let end = end_marker(section);

    let begin_idx = markdown.find(&begin)?;
    let after_begin = begin_idx + begin.len();
    let end_idx = markdown[after_begin..].find(&end).map(|i| after_begin + i)?;
    let content_begin_idx = after_begin;
    let content_end_idx = end_idx;
    Some(SectionSlice {
        begin_idx,
        end_idx: end_idx + end.len(),
        content_begin_idx,
        content_end_idx,
    })
}

pub fn extract_section_content(markdown: &str, section: Section) -> Option<String> {
    let s = find_section(markdown, section)?;
    Some(markdown[s.content_begin_idx..s.content_end_idx].to_string())
}

pub fn validate_markdown_has_sections(markdown: &str) -> anyhow::Result<()> {
    for &s in REQUIRED_SECTIONS {
        if find_section(markdown, s).is_none() {
            return Err(anyhow::anyhow!("missing section {}", s.name()));
        }
    }
    Ok(())
}

/// Parses an LLM response that contains one or more `<!-- LLM:... BEGIN --> ... <!-- LLM:... END -->` blocks.
/// Returns a map from section to the updated *content* between the markers.
pub fn parse_llm_section_updates(text: &str) -> BTreeMap<Section, String> {
    let mut out = BTreeMap::new();
    for &section in REQUIRED_SECTIONS {
        if let Some(slice) = find_section(text, section) {
            out.insert(
                section,
                text[slice.content_begin_idx..slice.content_end_idx].to_string(),
            );
        }
    }
    out
}

/// Applies updates to the content of section blocks while preserving the rest of the markdown byte-for-byte.
pub fn apply_section_updates(
    base_markdown: &str,
    updates: &BTreeMap<Section, String>,
) -> anyhow::Result<String> {
    validate_markdown_has_sections(base_markdown)?;

    let mut cur = base_markdown.to_string();

    // Replace from last to first so byte indices remain valid.
    let mut slices: Vec<(Section, SectionSlice)> = Vec::new();
    for (&section, _) in updates {
        if let Some(sl) = find_section(&cur, section) {
            slices.push((section, sl));
        }
    }
    slices.sort_by_key(|(_, sl)| sl.content_begin_idx);
    slices.reverse();

    for (section, sl) in slices {
        let new_content = updates.get(&section).cloned().unwrap_or_default();
        cur.replace_range(sl.content_begin_idx..sl.content_end_idx, &new_content);
    }

    Ok(cur)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_apply_updates_preserves_outer_text() {
        let base = "a\n<!-- LLM:ExecutiveSummary BEGIN -->\nold\n<!-- LLM:ExecutiveSummary END -->\nb\n<!-- LLM:EvidenceIndex BEGIN -->\nx\n<!-- LLM:EvidenceIndex END -->\n";
        // Minimal validation expects all sections; provide a smaller list by crafting a full template.
        let mut template = String::new();
        template.push_str("hdr\n");
        for &s in REQUIRED_SECTIONS {
            template.push_str(&begin_marker(s));
            template.push('\n');
            template.push_str("old\n");
            template.push_str(&end_marker(s));
            template.push('\n');
        }
        template.push_str("ftr\n");

        let mut resp = String::new();
        resp.push_str(&begin_marker(Section::ExecutiveSummary));
        resp.push_str("\nnew\n");
        resp.push_str(&end_marker(Section::ExecutiveSummary));
        resp.push('\n');

        let updates = parse_llm_section_updates(&resp);
        let updated = apply_section_updates(&template, &updates).unwrap();
        assert!(updated.contains("new"));
        assert!(updated.starts_with("hdr\n"));
        assert!(updated.ends_with("ftr\n"));
        let _ = base; // keep the small example as a sanity anchor
    }
}

