//! References from the Zotero that runs on this Mac. The plugin has no connection of its own (M19): the panels have
//! the small program ask Zotero (`CCIconSearch zotero <words>`), and this reads what it wrote.

use cc_core::mlr::citations::Reference;
use serde_json::Value;

/// What Zotero has, out of what the small program wrote, or why there is nothing to show. Empty when the program
/// could not be started.
pub(crate) fn said(text: &str) -> Result<Vec<Reference>, String> {
    if text.is_empty() {
        return Err("The Zotero search could not be started.".into());
    }
    let said: Value = serde_json::from_str(text).map_err(|_| "Zotero did not answer.")?;
    match said["status"].as_u64() {
        Some(status) => read(Some((status as u16, said["body"].as_str().unwrap_or_default().as_bytes()))),
        None if said["problem"] == "nobody" => read(None),
        None => Err("Zotero did not answer.".into()),
    }
}

/// Zotero's answer: the status and the body, `None` when nobody was listening.
fn read(answer: Option<(u16, &[u8])>) -> Result<Vec<Reference>, String> {
    let (status, body) = answer.ok_or("Open Zotero to search it.")?;
    match status {
        200 => {}
        403 => return Err("In Zotero, turn on Settings, Advanced, “Allow other applications on this computer to communicate with Zotero”.".into()),
        _ => return Err(format!("Zotero did not answer the search ({status}).")),
    }
    let items: Vec<Value> = serde_json::from_slice(body).map_err(|_| "Zotero did not answer.")?;
    Ok(items.iter().filter_map(reference).collect())
}

fn reference(item: &Value) -> Option<Reference> {
    let data = item.get("data")?;
    let say = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
    if ["note", "attachment", "annotation"].contains(&say("itemType").as_str()) {
        return None;
    }
    let part = |who: &Value, key: &str| who.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let creators = data.get("creators").and_then(Value::as_array);
    let mut authors: Vec<String> = creators
        .into_iter()
        .flatten()
        // These did not write it.
        .filter(|who| !["editor", "seriesEditor", "translator", "contributor", "reviewedAuthor", "bookAuthor"].contains(&part(who, "creatorType").as_str()))
        .map(|who| {
            // "JA" is two initials already.
            let initials: String = part(who, "firstName")
                .split([' ', '-', '.'])
                .flat_map(|name| name.chars().take(if name.chars().count() <= 3 && name.chars().all(char::is_uppercase) { 3 } else { 1 }))
                .collect();
            let name = format!("{}{} {initials}", part(who, "name"), part(who, "lastName"));
            name.trim().to_string()
        })
        .collect();
    // As AMA writes more than six.
    if authors.len() > 6 {
        authors.truncate(3);
        authors.push("et al".into());
    }
    // Newer versions of Zotero have a field for the PubMed number, older ones a line in "extra".
    let extra = format!("PMID:{}\n{}", say("PMID"), say("extra"));
    Some(Reference {
        id: format!("zotero:{}", item.get("key")?.as_str()?),
        authors: authors.join(", "),
        title: say("title"),
        journal_or_source: say("publicationTitle"),
        year: say("date").split(|c: char| !c.is_ascii_digit()).find(|run| run.len() == 4).and_then(|year| year.parse().ok()).unwrap_or(0),
        volume: say("volume"),
        issue: say("issue"),
        pages: say("pages"),
        doi: say("DOI"),
        pmid: extra.lines().filter_map(|line| line.strip_prefix("PMID:")).map(str::trim).find(|id| !id.is_empty()).unwrap_or_default().into(),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_zotero_answers_becomes_references() {
        let body = r#"[
            {"key":"AB12","data":{"itemType":"journalArticle","title":"A made-up trial","creators":[
                {"creatorType":"author","firstName":"Jane Ann","lastName":"Example"},{"creatorType":"editor","lastName":"Skip","firstName":"Ed"},
                {"creatorType":"author","name":"Example Study Group"}],
              "publicationTitle":"J Made Up Med","date":"March 2024","volume":"12","issue":"3","pages":"45-50","DOI":"10.0000/x","extra":"PMID: 1234567\nother"}},
            {"key":"N1","data":{"itemType":"note","note":"only a note"}}
        ]"#;
        let found = read(Some((200, body.as_bytes()))).unwrap();
        let wanted = Reference {
            id: "zotero:AB12".into(),
            authors: "Example JA, Example Study Group".into(),
            title: "A made-up trial".into(),
            journal_or_source: "J Made Up Med".into(),
            year: 2024,
            volume: "12".into(),
            issue: "3".into(),
            pages: "45-50".into(),
            doi: "10.0000/x".into(),
            pmid: "1234567".into(),
            ..Default::default()
        };
        assert_eq!(found, [wanted]);
    }

    #[test]
    fn the_pubmed_number_comes_from_its_own_field_or_from_extra() {
        for (data, wanted) in [(r#""PMID":"7654321""#, "7654321"), (r#""PMID":"","extra":"PMID: 1234567""#, "1234567"), (r#""title":"T""#, "")] {
            let body = format!(r#"[{{"key":"K","data":{{{data}}}}}]"#);
            assert_eq!(read(Some((200, body.as_bytes()))).unwrap()[0].pmid, wanted);
        }
    }

    #[test]
    fn many_authors_are_cut_after_three() {
        let creators: Vec<String> = (1..=7).map(|n| format!(r#"{{"creatorType":"author","lastName":"A{n}","firstName":"B"}}"#)).collect();
        let body = format!(r#"[{{"key":"K","data":{{"title":"T","creators":[{}]}}}}]"#, creators.join(","));
        assert_eq!(read(Some((200, body.as_bytes()))).unwrap()[0].authors, "A1 B, A2 B, A3 B, et al");
    }

    #[test]
    fn a_zotero_that_says_no_or_is_not_open_is_said_in_words() {
        assert!(read(Some((403, b"Local API is not enabled"))).unwrap_err().contains("Allow other applications"));
        assert_eq!(read(Some((500, b""))).unwrap_err(), "Zotero did not answer the search (500).");
        assert_eq!(read(Some((200, b"<html>"))).unwrap_err(), "Zotero did not answer.");
        assert_eq!(read(None).unwrap_err(), "Open Zotero to search it.");
    }

    #[test]
    fn what_the_small_program_writes_is_read() {
        let found = said(r#"{"status":200,"body":"[{\"key\":\"K\",\"data\":{\"title\":\"T\"}}]"}"#).unwrap();
        assert_eq!(found[0].id, "zotero:K");
        assert!(said(r#"{"status":403,"body":"Local API is not enabled"}"#).unwrap_err().contains("Allow other applications"));
        assert_eq!(said(r#"{"problem":"nobody"}"#).unwrap_err(), "Open Zotero to search it.");
        for broken in [r#"{"problem":"failed"}"#, r#"{"problem":"offline"}"#, "{", "null"] {
            assert_eq!(said(broken).unwrap_err(), "Zotero did not answer.", "{broken}");
        }
        assert_eq!(said("").unwrap_err(), "The Zotero search could not be started.");
    }

    #[test]
    fn only_those_who_wrote_it_are_its_authors() {
        let kinds = ["author", "editor", "seriesEditor", "translator", "contributor", "reviewedAuthor", "bookAuthor", "presenter"];
        let creators: Vec<String> = kinds.iter().map(|kind| format!(r#"{{"creatorType":"{kind}","lastName":"{kind}"}}"#)).collect();
        let body = format!(r#"[{{"key":"K","data":{{"title":"T","creators":[{}]}}}}]"#, creators.join(","));
        assert_eq!(read(Some((200, body.as_bytes()))).unwrap()[0].authors, "author, presenter");
    }

    #[test]
    fn joined_initials_stay_whole() {
        for (first, initials) in [("JA", "JA"), ("J.A.", "JA"), ("Jane Ann", "JA"), ("Jean-Paul", "JP"), ("MJK", "MJK"), ("Ann", "A"), ("ÉA", "ÉA")] {
            let body = format!(r#"[{{"key":"K","data":{{"creators":[{{"creatorType":"author","lastName":"Example","firstName":"{first}"}}]}}}}]"#);
            assert_eq!(read(Some((200, body.as_bytes()))).unwrap()[0].authors, format!("Example {initials}"), "{first}");
        }
    }
}
