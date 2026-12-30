/// Masks values that look like secrets. A safety net: callers must still not log secrets.
pub fn redact(text: &str) -> String {
    const MARKERS: [&str; 4] = ["apikey", "api_key", "password", "token"];
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let mut after_marker = false;
    // The trailing NUL flushes the last word and is removed again below.
    for ch in text.chars().chain(['\0']) {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            word.push(ch);
            continue;
        }
        if !word.is_empty() {
            let lower = word.to_ascii_lowercase();
            let is_marker = MARKERS.iter().any(|m| lower.ends_with(m));
            let is_key = word.len() >= 32 && word.chars().all(|c| c.is_ascii_hexdigit());
            out.push_str(if is_key || (after_marker && !is_marker) {
                "***"
            } else {
                &word
            });
            after_marker = is_marker;
            word.clear();
        }
        out.push(ch);
    }
    out.pop();
    out
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn masks_secrets() {
        for input in [
            "key 0123456789abcdef0123456789abcdef end",
            "http://h/api?apikey=hunter2&x=1",
            r#"{"password":"hunter2"}"#,
            "X-Api-Key: 0123456789ABCDEF0123456789ABCDEF",
            "token = hunter2",
        ] {
            let out = redact(input);
            assert!(out.contains("***"), "{input} -> {out}");
            assert!(!out.contains("hunter2") && !out.to_lowercase().contains("abcdef"));
        }
        assert_eq!(redact("port 8989, version 4.0"), "port 8989, version 4.0");
    }
}
