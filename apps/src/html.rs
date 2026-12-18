//! A small, forgiving HTML reader for the browser: it keeps what a person reads (headings,
//! paragraphs, lists, quotes, code) and the links, and drops scripts, styles, menus, forms
//! and the rest. No layout engine: pages become clean text, like a reader view.

/// One block of a page.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Title(String),
    Head(String),
    Text(String),
    Item(String),
    Quote(String),
    Code(String),
    /// A block that is just one link (a search result, a list of articles): (text, link index).
    Link(String, usize),
}

pub struct Page {
    pub title: String,
    pub blocks: Vec<Block>,
    /// (text, absolute URL)
    pub links: Vec<(String, String)>,
}

/// Decode HTML entities (named ones that matter, and numeric ones).
pub fn entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[1..].find(|c: char| c == ';' || c == '&' || c.is_whitespace()).map(|j| j + 1);
        match end.filter(|&j| j < 12 && rest.as_bytes().get(j) == Some(&b';')) {
            Some(j) => {
                let name = &rest[1..j];
                let ch = match name {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    "mdash" => Some('—'),
                    "ndash" => Some('–'),
                    "hellip" => Some('…'),
                    "rsquo" => Some('’'),
                    "lsquo" => Some('‘'),
                    "rdquo" => Some('”'),
                    "ldquo" => Some('“'),
                    "middot" => Some('·'),
                    "bull" => Some('•'),
                    "copy" => Some('©'),
                    "reg" => Some('®'),
                    "deg" => Some('°'),
                    "times" => Some('×'),
                    "rarr" => Some('>'), // the fonts have no arrows
                    "larr" => Some('←'),
                    _ if name.starts_with("#x") || name.starts_with("#X") => u32::from_str_radix(&name[2..], 16).ok().and_then(char::from_u32),
                    _ if name.starts_with('#') => name[1..].parse::<u32>().ok().and_then(char::from_u32),
                    _ => None,
                };
                match ch {
                    Some(c) => {
                        out.push(c);
                        rest = &rest[j + 1..];
                    }
                    None => {
                        out.push('&');
                        rest = &rest[1..];
                    }
                }
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The value of attribute `name` in a tag's inside (`a href="x" class=y`).
fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name).map(|i| i + from) {
        let before_ok = i == 0 || lower.as_bytes()[i - 1].is_ascii_whitespace();
        let after = lower[i + name.len()..].trim_start();
        if before_ok && after.starts_with('=') {
            let start = tag.len() - after.len() + 1;
            let v = tag[start..].trim_start();
            let val = match v.chars().next() {
                Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or(""),
                _ => v.split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or(""),
            };
            return Some(entities(val));
        }
        from = i + name.len();
    }
    None
}

/// Parts of pages marked as menus, language lists, share buttons and the like (class or id).
const JUNK: [&str; 27] = [
    "infobox", "metadata", "noprint", "coordinates", "mw-references",
    "menu", "navbar", "sidebar", "language", "lang-list", "interlanguage", "cookie", "share", "social", "breadcrumb", "toc",
    "navbox", "reflist", "mw-editsection", "hatnote", "banner", "advert", "promo", "newsletter", "related", "comments-link", "skip",
];
const VOID: [&str; 10] = ["br", "img", "hr", "input", "meta", "link", "source", "wbr", "col", "area"];

fn junk(inner: &str) -> bool {
    let c = attr(inner, "class").unwrap_or_default().to_ascii_lowercase() + " " + &attr(inner, "id").unwrap_or_default().to_ascii_lowercase();
    attr(inner, "aria-hidden").as_deref() == Some("true") || attr(inner, "hidden").is_some() || c.split(|ch: char| ch.is_whitespace()).any(|w| !w.is_empty() && JUNK.iter().any(|j| w.contains(j)))
}

const SKIP: [&str; 14] = ["script", "style", "noscript", "svg", "nav", "footer", "aside", "form", "template", "iframe", "button", "select", "head", "figcaption"];

/// Make an absolute URL from a link on page `base`.
pub fn join(base: &str, href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty() || href.starts_with('#') || href.starts_with("javascript:") || href.starts_with("mailto:") || href.starts_with("tel:") {
        return None;
    }
    let u = url::Url::parse(base).ok()?.join(href).ok()?;
    matches!(u.scheme(), "http" | "https").then(|| u.to_string())
}

pub fn parse(html: &str, base: &str) -> Page {
    let mut title = String::new();
    let mut blocks: Vec<Block> = vec![];
    let mut links: Vec<(String, String)> = vec![];
    let mut text = String::new(); // the block being read
    let mut kind = "p"; // its kind
    let mut skip: Vec<String> = vec![]; // open tags whose content is dropped
    let mut in_title = false;
    let mut pre = 0usize;
    // the link being read: (href, text start in `text`, links in this block so far)
    let mut link: Option<(String, usize)> = None;
    let mut block_links: Vec<usize> = vec![];

    // the main content, when the page marks it
    let lower = html.to_ascii_lowercase();
    let body = ["<main", "<article", "<div id=\"content", "<div id=\"main", "<body"]
        .iter()
        .find_map(|m| lower.find(m))
        .map(|i| &html[i..])
        .unwrap_or(html);
    if let Some(t) = lower.find("<title").and_then(|i| lower[i..].find('>').map(|j| i + j + 1)) {
        let end = lower[t..].find("</title").map(|e| t + e).unwrap_or(t);
        title = entities(html[t..end].trim()).split_whitespace().collect::<Vec<_>>().join(" ");
    }

    let flush = |text: &mut String, kind: &str, blocks: &mut Vec<Block>, block_links: &mut Vec<usize>, links: &Vec<(String, String)>| {
        let text_clean = text.replace('\u{feff}', "").replace('\u{200b}', "");
        let t = if kind == "pre" { text_clean.trim_end().to_string() } else { text_clean.split_whitespace().collect::<Vec<_>>().join(" ") };
        if !t.is_empty() {
            // a block that is only one link
            let only = block_links.len() == 1 && links[block_links[0]].0.split_whitespace().collect::<Vec<_>>().join(" ") == t;
            blocks.push(if only {
                Block::Link(t, block_links[0])
            } else {
                match kind {
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Block::Head(t),
                    "li" | "dt" | "dd" => Block::Item(t),
                    "blockquote" => Block::Quote(t),
                    "pre" => Block::Code(t),
                    _ => Block::Text(t),
                }
            });
        }
        text.clear();
        block_links.clear();
    };

    let mut rest = body;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            if skip.is_empty() {
                text.push_str(&entities(rest));
            }
            break;
        };
        if skip.is_empty() && !in_title {
            let chunk = entities(&rest[..lt]);
            if pre > 0 { text.push_str(&chunk) } else { text.push_str(&chunk.replace('\n', " ")) }
        }
        rest = &rest[lt..];
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map(|e| &rest[e + 3..]).unwrap_or("");
            continue;
        }
        // the tag's end: a '>' outside quoted attributes
        let gt = {
            let mut q: Option<u8> = None;
            rest.bytes().enumerate().skip(1).find(|&(_, b)| match q {
                Some(c) if b == c => {
                    q = None;
                    false
                }
                Some(_) => false,
                None if b == b'"' || b == b'\'' => {
                    q = Some(b);
                    false
                }
                None => b == b'>',
            })
        };
        let Some((gt, _)) = gt else { break };
        let inner = &rest[1..gt];
        rest = &rest[gt + 1..];
        let closing = inner.starts_with('/');
        let name: String = inner.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        // dropped parts: wait for their end tag (counting the same tags opened inside them)
        let void = VOID.contains(&name.as_str()) || inner.ends_with('/');
        let starts_junk = !closing && !void && skip.is_empty() && matches!(name.as_str(), "div" | "ul" | "ol" | "section" | "span" | "table" | "header" | "p") && junk(inner);
        if SKIP.contains(&name.as_str()) || starts_junk || (!skip.is_empty() && !void) {
            if closing {
                if let Some(p) = skip.iter().rposition(|s| *s == name) {
                    skip.truncate(p);
                }
            } else if !void {
                skip.push(name.clone());
            }
            if name == "script" || name == "style" {
                // their insides may hold '<': jump straight to the end tag
                if !closing {
                    let end = format!("</{name}");
                    let l = rest.to_ascii_lowercase();
                    rest = l.find(&end).map(|e| &rest[e..]).unwrap_or("");
                }
            }
            continue;
        }
        if !skip.is_empty() {
            continue;
        }
        if name == "title" {
            in_title = !closing;
            continue;
        }
        match name.as_str() {
            "a" if !closing => {
                link = attr(inner, "href").and_then(|h| join(base, &h)).map(|h| (h, text.len()));
            }
            "a" => {
                if let Some((href, start)) = link.take() {
                    let t = text.get(start..).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
                    if !t.is_empty() {
                        block_links.push(links.len());
                        links.push((t, href));
                    }
                }
            }
            "img" if !closing => {
                if let Some(alt) = attr(inner, "alt").filter(|a| !a.trim().is_empty() && a.len() < 120) {
                    text.push_str(&format!(" [{}] ", alt.trim()));
                }
            }
            "br" => text.push(if pre > 0 { '\n' } else { ' ' }),
            "pre" => {
                flush(&mut text, kind, &mut blocks, &mut block_links, &links);
                if closing {
                    pre = pre.saturating_sub(1);
                    kind = "p";
                } else {
                    pre += 1;
                    kind = "pre";
                }
            }
            "p" | "div" | "li" | "dt" | "dd" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "tr" | "section" | "article" | "header" | "ul" | "ol" | "table" | "hr" | "main" | "td" | "th" => {
                if pre > 0 {
                    continue;
                }
                flush(&mut text, kind, &mut blocks, &mut block_links, &links);
                kind = if closing {
                    "p"
                } else {
                    match name.as_str() {
                        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" | "dt" | "dd" | "blockquote" => match name.as_str() {
                            "h1" => "h1",
                            "h2" => "h2",
                            "h3" => "h3",
                            "h4" => "h4",
                            "h5" => "h5",
                            "h6" => "h6",
                            "li" => "li",
                            "dt" => "dt",
                            "dd" => "dd",
                            _ => "blockquote",
                        },
                        _ => "p",
                    }
                };
            }
            _ => {}
        }
    }
    flush(&mut text, kind, &mut blocks, &mut block_links, &links);
    // the page's own first heading as its title when it repeats it
    if let Some(Block::Head(h)) = blocks.first() {
        if title.is_empty() || title.starts_with(h.as_str()) {
            title = h.clone();
            blocks.remove(0);
        }
    }
    if !title.is_empty() {
        blocks.insert(0, Block::Title(title.clone()));
    }
    Page { title, blocks, links }
}

/// Search results from DuckDuckGo's plain HTML page: (title, URL, snippet).
pub fn ddg_results(html: &str) -> Vec<(String, String, String)> {
    let mut out = vec![];
    for part in html.split("class=\"result__a\"").skip(1) {
        let Some(href) = attr(&format!(" {}", &part[..part.find('>').unwrap_or(0)]), "href") else { continue };
        let title_html = part.split_once('>').map(|x| x.1).unwrap_or("").split("</a>").next().unwrap_or("");
        let title = strip(title_html);
        // the real address is in uddg=
        let real = href
            .split_once("uddg=")
            .map(|(_, v)| url::form_urlencoded::parse(format!("u={}", v.split('&').next().unwrap_or("")).as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default())
            .unwrap_or_else(|| href.clone());
        if !real.starts_with("http") || real.contains("duckduckgo.com/y.js") {
            continue;
        }
        let snippet = part.split_once("class=\"result__snippet\"").and_then(|(_, s)| s.split_once('>')).map(|(_, s)| strip(s.split("</a>").next().unwrap_or(""))).unwrap_or_default();
        out.push((title, real, snippet));
    }
    out
}

fn strip(h: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in h.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    entities(&out).split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_page() {
        let html = r#"<html><head><title>Test page</title><style>p{}</style></head><body>
            <nav><a href="/x">Menu</a></nav>
            <h1>Hello &amp; welcome</h1>
            <p>Some <b>bold</b> text and <a href="/about">a link</a>.</p>
            <ul><li><a href="https://example.org/one">One</a></li><li>Two</li></ul>
            <script>if (a < b) { document.write("<p>no</p>") }</script>
            <pre>line 1
line 2</pre>
            <footer>bye</footer></body></html>"#;
        let p = parse(html, "https://example.com/dir/page");
        assert_eq!(p.title, "Test page");
        assert_eq!(p.blocks[0], Block::Title("Test page".into()));
        assert_eq!(p.blocks[1], Block::Head("Hello & welcome".into()));
        assert!(p.blocks.contains(&Block::Text("Some bold text and a link .".into())) || p.blocks.contains(&Block::Text("Some bold text and a link.".into())), "{:?}", p.blocks);
        assert!(p.blocks.contains(&Block::Item("Two".into())));
        assert!(p.blocks.iter().any(|b| matches!(b, Block::Link(t, _) if t == "One")));
        assert!(p.blocks.contains(&Block::Code("line 1\nline 2".into())), "{:?}", p.blocks);
        assert!(!p.blocks.iter().any(|b| format!("{b:?}").contains("Menu") || format!("{b:?}").contains("bye") || format!("{b:?}").contains("no")));
        assert_eq!(p.links[0], ("a link".into(), "https://example.com/about".into()));
    }

    #[test]
    fn decodes_entities() {
        assert_eq!(entities("a &lt;b&gt; &#39;c&#x27; &amp;amp; &unknown; & x"), "a <b> 'c' &amp; &unknown; & x");
    }

    #[test]
    fn reads_search_results() {
        let h = r#"<a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.rust-lang.org%2F&amp;rut=abc">Rust <b>Programming</b> Language</a>
        <a class="result__snippet" href="x">A language empowering <b>everyone</b>.</a>"#;
        let r = ddg_results(h);
        assert_eq!(r, vec![("Rust Programming Language".into(), "https://www.rust-lang.org/".into(), "A language empowering everyone.".into())]);
    }
}
