use super::*;

fn hit(query: &str, most: usize) -> String {
    look_up(query, most).unwrap_or_else(|| panic!("nothing for {query}"))
}

#[test]
fn every_page_splits_into_sections_with_text() {
    let all = sections();
    for page in PAGES {
        let title = page
            .lines()
            .next()
            .unwrap_or("")
            .trim_start_matches('#')
            .trim();
        assert!(all.iter().any(|s| s.page == title), "{title}");
    }
    assert!(
        all.iter()
            .all(|s| !s.text.is_empty() || s.heading.is_empty())
    );
}

#[test]
fn a_question_finds_the_section_that_names_it() {
    let found = hit("where do I turn on the sandbox?", MOST);
    assert!(found.contains("Sandbox"), "{found}");
    let found = hit("pair my phone", MOST);
    assert!(
        found.starts_with("## Where each setting is > Phone"),
        "{found}"
    );
    let found = hit("keyboard shortcuts", MOST);
    assert!(found.contains("> Keyboard"), "{found}");
}

#[test]
fn an_answer_stays_within_its_size() {
    let found = hit("task agents settings access keep", 1_000);
    assert!(found.len() <= 1_000);
    assert!(!found.is_empty());
}

#[test]
fn words_skip_fillers_and_plurals() {
    assert_eq!(words("Where are my Settings in Ovra?"), ["setting"]);
    assert_eq!(words("access"), ["access"]);
    assert_eq!(look_up("where is it", MOST), None);
    // Only the query's start counts.
    let long = format!("{} phone", "keys ".repeat(2_000));
    assert_eq!(words(&long), ["keys"]);
}

#[test]
fn contents_lists_every_page() {
    let listed = contents();
    assert!(listed.contains("Where each setting is\n- General"));
    assert!(listed.contains("Keep, Discard and Undo"));
}
