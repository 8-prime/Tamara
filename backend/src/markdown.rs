//! A deliberately small Markdown subset for operator-provided legal texts.
//!
//! Every character of the input is HTML-escaped; raw HTML is shown as text and
//! never interpreted. Only the tags produced here can appear in the output:
//! headings, paragraphs, lists, block quotes, rules, strong/emphasis, inline
//! code, line breaks (every line break inside a paragraph is kept) and links with `https:`, `http:`, `mailto:`, `tel:`,
//! relative or fragment targets. Other link targets render as plain text.

pub(crate) fn render(source: &str) -> String {
    let mut out = String::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut list: Option<(&'static str, Vec<String>)> = None;
    let mut quote: Vec<&str> = Vec::new();

    fn flush_paragraph(out: &mut String, lines: &mut Vec<&str>) {
        if lines.is_empty() {
            return;
        }
        out.push_str("<p>");
        out.push_str(&inline_lines(lines));
        out.push_str("</p>\n");
        lines.clear();
    }
    fn flush_list(out: &mut String, list: &mut Option<(&'static str, Vec<String>)>) {
        if let Some((tag, items)) = list.take() {
            out.push_str(&format!("<{tag}>\n"));
            for item in items {
                out.push_str(&format!("<li>{}</li>\n", inline(item.trim())));
            }
            out.push_str(&format!("</{tag}>\n"));
        }
    }
    fn flush_quote(out: &mut String, lines: &mut Vec<&str>) {
        if lines.is_empty() {
            return;
        }
        out.push_str("<blockquote><p>");
        out.push_str(&inline_lines(lines));
        out.push_str("</p></blockquote>\n");
        lines.clear();
    }

    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush_paragraph(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            flush_quote(&mut out, &mut quote);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('>') {
            flush_paragraph(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            quote.push(rest.strip_prefix(' ').unwrap_or(rest));
            continue;
        }
        flush_quote(&mut out, &mut quote);
        if let Some((level, text)) = heading(trimmed) {
            flush_paragraph(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            out.push_str(&format!("<h{level}>{}</h{level}>\n", inline(text)));
            continue;
        }
        if is_rule(trimmed) {
            flush_paragraph(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            out.push_str("<hr>\n");
            continue;
        }
        if let Some((tag, text)) = list_item(trimmed) {
            flush_paragraph(&mut out, &mut paragraph);
            if list.as_ref().is_some_and(|(current, _)| *current != tag) {
                flush_list(&mut out, &mut list);
            }
            list.get_or_insert((tag, Vec::new())).1.push(text.into());
            continue;
        }
        // Indented lines continue the previous list item.
        if line.starts_with([' ', '\t'])
            && let Some((_, items)) = list.as_mut()
            && let Some(last) = items.last_mut()
        {
            last.push(' ');
            last.push_str(trimmed);
            continue;
        }
        flush_list(&mut out, &mut list);
        paragraph.push(line);
    }
    flush_paragraph(&mut out, &mut paragraph);
    flush_list(&mut out, &mut list);
    flush_quote(&mut out, &mut quote);
    out
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &line[level..];
    if !rest.starts_with(' ') {
        return None;
    }
    Some((level, rest.trim().trim_end_matches('#').trim_end()))
}

fn is_rule(line: &str) -> bool {
    let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3
        && ["-", "*", "_"]
            .iter()
            .any(|m| compact.chars().all(|c| c.to_string() == *m))
}

fn list_item(line: &str) -> Option<(&'static str, &str)> {
    for marker in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(marker) {
            return Some(("ul", rest));
        }
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits) {
        let rest = &line[digits..];
        if let Some(text) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some(("ol", text));
        }
    }
    None
}

/// Keeps the operator's line breaks, so addresses need no special syntax.
fn inline_lines(lines: &[&str]) -> String {
    lines
        .iter()
        .map(|line| inline(line.trim()))
        .collect::<Vec<_>>()
        .join("<br>\n")
}

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn safe_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    ["https://", "http://", "mailto:", "tel:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
        || (url.starts_with('/') && !url.starts_with("//"))
        || url.starts_with('#')
}

fn inline(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let find = |from: usize, pattern: &[char]| -> Option<usize> {
        (from..chars.len()).find(|&j| chars[j..].starts_with(pattern))
    };
    let slice = |a: usize, b: usize| -> String { chars[a..b].iter().collect() };
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() {
            out.push_str(&escape(&chars[i + 1].to_string()));
            i += 2;
            continue;
        }
        if c == '`'
            && let Some(end) = find(i + 1, &['`'])
        {
            out.push_str(&format!("<code>{}</code>", escape(&slice(i + 1, end))));
            i = end + 1;
            continue;
        }
        if c == '*'
            && chars.get(i + 1) == Some(&'*')
            && let Some(end) = find(i + 2, &['*', '*'])
            && end > i + 2
        {
            out.push_str(&format!("<strong>{}</strong>", inline(&slice(i + 2, end))));
            i = end + 2;
            continue;
        }
        let word_start = i == 0 || !chars[i - 1].is_alphanumeric();
        if (c == '*' || (c == '_' && word_start))
            && chars.get(i + 1).is_some_and(|n| !n.is_whitespace())
            && let Some(end) = find(i + 1, &[c])
            && end > i + 1
        {
            out.push_str(&format!("<em>{}</em>", inline(&slice(i + 1, end))));
            i = end + 1;
            continue;
        }
        if c == '['
            && let Some(close) = find(i + 1, &[']', '('])
            && let Some(end) = find(close + 2, &[')'])
        {
            let label = slice(i + 1, close);
            let url = slice(close + 2, end);
            if safe_url(url.trim()) {
                out.push_str(&format!(
                    "<a href=\"{}\" rel=\"noopener noreferrer\">{}</a>",
                    escape(url.trim()),
                    inline(&label)
                ));
            } else {
                out.push_str(&inline(&label));
            }
            i = end + 1;
            continue;
        }
        out.push_str(&escape(&c.to_string()));
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::render;

    #[test]
    fn renders_the_supported_subset() {
        let html = render(
            "# Titel\n\nEin **wichtiger** und *betonter* Text mit `Code`.\nZweite Zeile.\n\n- eins\n- zwei\n  fortgesetzt\n\n1. erstens\n2. zweitens\n\n> Zitat\n\n---\n\n[Mail](mailto:dsb@schule.example) [Web](https://schule.example/a?b=1&c=2)",
        );
        assert!(html.contains("<h1>Titel</h1>"));
        assert!(html.contains("<strong>wichtiger</strong>"));
        assert!(html.contains("<em>betonter</em>"));
        assert!(html.contains("<code>Code</code>.<br>\nZweite Zeile."));
        assert!(html.contains("<li>zwei fortgesetzt</li>"));
        assert!(html.contains("<ol>\n<li>erstens</li>"));
        assert!(html.contains("<blockquote><p>Zitat</p></blockquote>"));
        assert!(html.contains("<hr>"));
        assert!(html.contains("href=\"mailto:dsb@schule.example\""));
        assert!(html.contains("href=\"https://schule.example/a?b=1&amp;c=2\""));
        // Placeholders in square brackets stay readable text.
        assert_eq!(render("[Name der Schule]"), "<p>[Name der Schule]</p>\n");
        assert_eq!(render("snake_case_name"), "<p>snake_case_name</p>\n");
    }

    #[test]
    fn raw_html_and_scripts_are_escaped() {
        let html = render(
            "<script>alert(1)</script>\n\n<img src=x onerror=alert(2)>\n\n# <b>Kopf</b>\n\n- <iframe src=\"https://evil.example\"></iframe>\n\n**<svg onload=alert(3)>**",
        );
        for forbidden in ["<script", "<img", "<b>", "<iframe", "<svg"] {
            assert!(!html.contains(forbidden), "{forbidden} in {html}");
        }
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(html.contains("&lt;img src=x onerror=alert(2)&gt;"));
    }

    #[test]
    fn dangerous_link_targets_are_dropped() {
        for target in [
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "vbscript:msgbox",
            "//evil.example",
            "java\tscript:alert(1)",
        ] {
            let html = render(&format!("[Klick]({target})"));
            assert!(!html.contains("href"), "{target}: {html}");
            assert!(html.contains("Klick"));
        }
        let html = render("[x](https://a.example/\"onmouseover=\"alert(1))");
        assert!(!html.contains("\"onmouseover"), "{html}");
        let html = render("[<script>](https://a.example)");
        assert!(html.contains("&lt;script&gt;"), "{html}");
    }
}
