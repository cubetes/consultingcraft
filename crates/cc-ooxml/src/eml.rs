//! Writes a mail draft with one attachment, which Outlook and Apple Mail open ready to send.

use crate::base64_encode;

const BOUNDARY: &str = "=_ConsultingCraft";

pub fn draft(subject: &str, body: &str, file_name: &str, mime: &str, file: &[u8]) -> String {
    let (subject, file_name, mime) = (clean(subject), clean(file_name), clean(mime));
    let fallback: String =
        file_name.chars().map(|c| if c.is_ascii() && !"\"\\/".contains(c) { c } else { '_' }).collect();
    let mut disposition = format!("attachment;\r\n filename=\"{fallback}\"");
    if !file_name.is_ascii() {
        disposition += &format!(";\r\n filename*=UTF-8''{}", percent(&file_name));
    }
    let body = body.replace("\r\n", "\n").replace('\n', "\r\n");
    format!(
        "Subject: {}\r\nX-Unsent: 1\r\nX-Uniform-Type-Identifier: com.apple.mail-draft\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"{BOUNDARY}\"\r\n\r\n\
         --{BOUNDARY}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\
         --{BOUNDARY}\r\nContent-Type: {mime};\r\n name=\"{fallback}\"\r\nContent-Transfer-Encoding: base64\r\n\
         Content-Disposition: {disposition}\r\n\r\n{}--{BOUNDARY}--\r\n",
        header_text(&subject),
        lines(body.as_bytes()),
        lines(file),
    )
}

/// Without line breaks or other control characters, so nothing can add a header.
fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// Base64 in lines of 76, each with its line end.
fn lines(bytes: &[u8]) -> String {
    // 57 bytes make 76 characters.
    bytes.chunks(57).map(|c| base64_encode(c) + "\r\n").collect()
}

/// RFC 2047 encoded words, unless the text is printable ASCII that fits on one line.
fn header_text(text: &str) -> String {
    if text.len() <= 69 && text.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return text.to_string();
    }
    // 39 bytes keep the first line, with `Subject: `, within 76 characters.
    let mut chunks = vec![String::new()];
    for c in text.chars() {
        if chunks.last().is_some_and(|chunk| chunk.len() + c.len_utf8() > 39) {
            chunks.push(String::new());
        }
        chunks.last_mut().into_iter().for_each(|chunk| chunk.push(c));
    }
    let words: Vec<String> = chunks.iter().map(|c| format!("=?UTF-8?B?{}?=", base64_encode(c.as_bytes()))).collect();
    words.join("\r\n ")
}

fn percent(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base64_decode;

    fn decode(text: &str) -> Vec<u8> {
        base64_decode(&text.split_whitespace().collect::<String>()).unwrap()
    }

    fn header(mail: &str) -> &str {
        mail.split("\r\n\r\n").next().unwrap()
    }

    #[test]
    fn a_draft_holds_the_text_and_the_file() {
        let file: Vec<u8> = (0..=255).cycle().take(1000).collect();
        let body = "Hello,\nsee attached. ".repeat(20);
        let mail = draft("Q3 deck", &body, "deck.pptx", "application/vnd.ms-powerpoint", &file);
        for line in ["Subject: Q3 deck", "X-Unsent: 1", "X-Uniform-Type-Identifier: com.apple.mail-draft",
            "MIME-Version: 1.0", "Content-Type: multipart/mixed; boundary=\"=_ConsultingCraft\""]
        {
            assert!(header(&mail).split("\r\n").any(|l| l == line), "{line}");
        }
        assert!(!mail.replace("\r\n", "").contains(['\r', '\n']));
        assert!(mail.split("\r\n").all(|l| l.len() <= 78));
        assert!(mail.ends_with("\r\n--=_ConsultingCraft--\r\n"));
        let parts: Vec<&str> = mail.split("--=_ConsultingCraft").collect();
        assert!(parts[1].contains("Content-Type: text/plain; charset=utf-8"));
        assert_eq!(decode(parts[1].split_once("\r\n\r\n").unwrap().1), body.replace('\n', "\r\n").as_bytes());
        assert!(parts[2].contains("Content-Disposition: attachment;\r\n filename=\"deck.pptx\""));
        assert!(!parts[2].contains("filename*"));
        assert_eq!(decode(parts[2].split_once("\r\n\r\n").unwrap().1), file);
    }

    #[test]
    fn a_long_subject_with_accents_reads_back() {
        let subject = "Présentation des résultats 🚀 ".repeat(5);
        let mail = draft(&subject, "", "a.pptx", "x/y", b"");
        let value = header(&mail).strip_prefix("Subject: ").unwrap().split("\r\nX-Unsent").next().unwrap();
        let words: Vec<&str> = value.split("\r\n ").collect();
        assert!(words.len() > 1);
        let decoded: String = words
            .iter()
            .map(|word| {
                assert!(word.len() <= 75);
                let coded = word.strip_prefix("=?UTF-8?B?").unwrap().strip_suffix("?=").unwrap();
                String::from_utf8(decode(coded)).unwrap()
            })
            .collect();
        assert_eq!(decoded, subject);
    }

    #[test]
    fn line_breaks_cannot_add_headers() {
        let mail = draft("a\r\nBcc: x@y.z", "", "f\r\nBcc: x@y.z", "x/y\r\nBcc: x@y.z", b"1");
        assert!(mail.split("\r\n").all(|l| !l.starts_with("Bcc")));
    }

    #[test]
    fn a_file_name_with_accents_and_quotes_has_both_forms() {
        let mail = draft("s", "", "Übersicht \"Q3\".pptx", "x/y", b"1");
        assert!(mail.contains("name=\"_bersicht _Q3_.pptx\""));
        assert!(mail.contains("filename=\"_bersicht _Q3_.pptx\";\r\n filename*=UTF-8''%C3%9Cbersicht%20%22Q3%22.pptx\r\n"));
    }
}
