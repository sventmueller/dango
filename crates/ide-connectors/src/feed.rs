//! A feed as a connection of the app's own (docs/phase-42.md, E603, E614): RSS or Atom at the address the user typed,
//! read without any sign-in. Everything in it is a stranger's text.

use std::io::Read;

use ide_net::{Net, Request, never_sent};
use mail_parser::DateTime;
use mail_parser::decoders::charsets::charset_decoder;
use mail_parser::decoders::html::html_to_text;
use roxmltree::{Document, Node, ParsingOptions};
use serde_json::{Value, json};

use crate::mail::plain;
use crate::mcp::{Failure, Listed, Outcome, Part, Peer};
use crate::news::Trigger;
use crate::recipe::{Action, Class};

/// What agents are told it is good for.
pub(crate) const PURPOSE: &str = "a news feed";

pub(crate) const READ: &str = "read_feed";

/// The most of a feed that is read, in bytes and in parts of its document.
const MOST: u64 = 8 * 1024 * 1024;
const NODES: u32 = 200_000;
/// Why an answer is no feed.
pub(crate) const NO_FEED: &str = "there is no RSS or Atom feed at this address that can be read";
/// How many entries are listed, and how many characters of each part of one.
const ENTRIES: usize = 200;
const LINE: usize = 500;
const TEXT: usize = 4000;

pub(crate) struct Feed<'a> {
    pub net: &'a dyn Net,
    pub address: &'a str,
}

/// The one action of every feed.
pub(crate) fn actions() -> Vec<Action> {
    let judged = |listed: Listed| Action {
        class: Class::Read,
        private: false,
        foreign: true,
        fields: std::collections::BTreeMap::new(),
        trigger: Some(Trigger {
            id: "id".into(),
            gaps: true,
        }),
        judged: true,
        name: listed.name,
        title: listed.title,
        description: listed.description,
        schema: listed.schema,
    };
    listed().into_iter().map(judged).collect()
}

fn listed() -> Vec<Listed> {
    vec![Listed {
        name: READ.into(),
        title: None,
        description: "Lists the entries of the feed as a JSON array, each with id, title, link, date and text".into(),
        schema: json!({"type": "object", "additionalProperties": false, "properties": {}}),
        says_it_reads: true,
    }]
}

impl Feed<'_> {
    fn read(&self) -> Result<Vec<Value>, Failure> {
        let accept = "application/atom+xml, application/rss+xml, application/xml;q=0.9, text/xml;q=0.8, */*;q=0.1";
        let request = Request {
            method: "GET",
            url: self.address,
            headers: &[("Accept".into(), accept.into())],
            body: b"",
        };
        let reply = self.net.once(&request).map_err(|error| {
            if never_sent(&error) {
                Failure::NotSent(error.to_string())
            } else {
                Failure::Unclear(error.to_string())
            }
        })?;
        match reply.status {
            200..300 => {}
            429 => return Err(Failure::Busy(None)),
            500.. => return Err(Failure::Unclear(format!("HTTP {}", reply.status))),
            status => {
                let to = reply.header("location").map(|to| format!(": it is now at {to}"));
                return Err(Failure::Refused(format!("HTTP {status}{}", to.unwrap_or_default())));
            }
        }
        let named = reply.header("content-type").and_then(charset).map(str::to_owned);
        let mut bytes = Vec::new();
        let read = reply.body.take(MOST + 1).read_to_end(&mut bytes);
        read.map_err(|error| Failure::Unclear(error.to_string()))?;
        if bytes.len() as u64 > MOST {
            return Err(Failure::Refused("the feed is too large".into()));
        }
        entries(&decoded(&bytes, named.as_deref())).map_err(|why| Failure::Malformed(why.to_owned()))
    }
}

/// The charset in `text/xml; charset="utf-8"`.
fn charset(kind: &str) -> Option<&str> {
    let parts = kind.split(';').skip(1);
    let named = parts.filter_map(|part| part.split_once('='));
    let mut charsets = named.filter(|(name, _)| name.trim().eq_ignore_ascii_case("charset"));
    charsets.next().map(|(_, value)| value.trim().trim_matches('"'))
}

/// The encoding in `<?xml version="1.0" encoding="iso-8859-1"?>`.
fn declared(bytes: &[u8]) -> Option<String> {
    let start = String::from_utf8_lossy(bytes.get(..bytes.len().min(200))?).into_owned();
    let (declaration, _) = start.trim_start().strip_prefix("<?xml")?.split_once("?>")?;
    let (_, rest) = declaration.split_once("encoding")?;
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let quote = rest.chars().next().filter(|quote| matches!(quote, '"' | '\''))?;
    rest.split(quote).nth(1).map(str::to_owned)
}

fn decoded(bytes: &[u8], named: Option<&str>) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    let named = named.map(str::to_owned).or_else(|| declared(bytes));
    let decode = named.and_then(|name| charset_decoder(name.to_ascii_lowercase().as_bytes()));
    decode.map_or_else(|| String::from_utf8_lossy(bytes).into_owned(), |decode| decode(bytes))
}

/// The entries of the feed `text`, as it orders them.
fn entries(text: &str) -> Result<Vec<Value>, &'static str> {
    let options = ParsingOptions {
        nodes_limit: NODES,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(text, options).map_err(|_| NO_FEED)?;
    let root = document.root_element();
    if !matches!(root.tag_name().name(), "rss" | "feed" | "RDF") {
        return Err(NO_FEED);
    }
    let is_entry = |node: &Node<'_, '_>| node.is_element() && matches!(node.tag_name().name(), "item" | "entry");
    let found = root.descendants().filter(is_entry).take(ENTRIES);
    Ok(found.map(|entry| listing(&entry)).collect())
}

fn listing(entry: &Node<'_, '_>) -> Value {
    let field = |names: &[&str]| {
        names.iter().find_map(|name| {
            let mut fields = entry.children().filter(|node| node.tag_name().name() == *name);
            fields.next().map(|node| words(&node)).filter(|text| !text.is_empty())
        })
    };
    let line = |names: &[&str]| field(names).map(|text| plain(&readable(&text).replace(['\n', '\t'], " "), LINE));
    let (title, link) = (line(&["title"]), link(entry));
    let date = field(&["pubDate", "published", "updated", "date"]);
    let text = field(&["encoded", "content", "description", "summary"]);
    // Without an id of its own an entry is known by where it leads, and without that by what it says.
    let id = field(&["guid", "id"]).or_else(|| link.clone()).unwrap_or_else(|| {
        let whole = json!([title, date, text]);
        crate::recipe::mark(&whole.to_string())
    });
    json!({
        "id": id,
        "title": title,
        "link": link,
        "date": date.and_then(|date| {
            let read = DateTime::parse_rfc822(&date).or_else(|| DateTime::parse_rfc3339(&date));
            read.filter(DateTime::is_valid).map(|date| date.to_rfc3339())
        }),
        "text": text.map(|text| plain(&readable(&text), TEXT)),
    })
}

/// All text below `node`.
fn words(node: &Node<'_, '_>) -> String {
    let texts = node.descendants().filter(Node::is_text).filter_map(|node| node.text());
    texts.collect::<String>().trim().to_owned()
}

/// `text` without the HTML most feeds have in it.
fn readable(text: &str) -> String {
    if text.contains(['<', '&']) {
        html_to_text(text).trim().to_owned()
    } else {
        text.to_owned()
    }
}

fn link(entry: &Node<'_, '_>) -> Option<String> {
    let links = || entry.children().filter(|node| node.tag_name().name() == "link");
    let is_page = |node: &Node<'_, '_>| node.attribute("rel").is_none_or(|rel| rel == "alternate");
    let by_attribute = links().filter(is_page).find_map(|node| node.attribute("href"));
    let link =
        (by_attribute.map(str::to_owned)).or_else(|| links().map(|node| words(&node)).find(|text| !text.is_empty()));
    link.map(|link| plain(&link, 2000))
}

impl Peer for Feed<'_> {
    fn ready(&self) -> Result<(), Failure> {
        self.read().map(drop)
    }

    fn tools(&self) -> Result<Vec<Listed>, Failure> {
        Ok(listed())
    }

    fn call(&self, _: &Listed, _: &Value) -> Result<Outcome, Failure> {
        Ok(Outcome {
            parts: vec![Part::Text(Value::Array(self.read()?).to_string())],
            failed: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = r#"<?xml version="1.0"?><rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/"><channel>
        <title>News</title><link>https://example.com</link>
        <item><title>One &amp; only</title><link>https://example.com/1</link><guid isPermaLink="false">g-1</guid>
          <pubDate>Mon, 28 Dec 2026 08:00:00 GMT</pubDate><description><![CDATA[<p>First <b>text</b></p>]]></description></item>
        <item><title>Two</title><link>https://example.com/2</link></item>
        <item><title>Three</title></item></channel></rss>"#;

    #[test]
    fn rss_and_atom_become_entries_with_ids_of_their_own() {
        let found = entries(RSS).unwrap();
        assert_eq!(found[0]["id"], "g-1");
        assert_eq!(found[0]["title"], "One & only");
        assert_eq!(found[0]["text"], "First text");
        assert!(found[0]["date"].as_str().unwrap().starts_with("2026-12-28T08:00:00"));
        assert_eq!(found[1]["id"], "https://example.com/2");
        assert_eq!(
            found[2]["id"],
            entries(RSS).unwrap()[2]["id"],
            "the same one keeps its mark"
        );
        let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom"><id>all</id><entry><id>urn:1</id><title type="html">A</title>
            <link rel="self" href="https://example.com/self"/><link href="https://example.com/a"/>
            <updated>2026-12-28T08:00:00Z</updated><summary>Short</summary></entry></feed>"#;
        let found = entries(atom).unwrap();
        assert_eq!(
            (
                found[0]["id"].as_str(),
                found[0]["link"].as_str(),
                found[0]["text"].as_str()
            ),
            (Some("urn:1"), Some("https://example.com/a"), Some("Short"))
        );
    }

    #[test]
    fn neither_a_page_nor_a_document_with_entities_is_a_feed() {
        assert!(entries("<html><body/></html>").is_err());
        assert!(entries("no xml").is_err());
        let bomb =
            r#"<!DOCTYPE rss [<!ENTITY a "aaaa"><!ENTITY b "&a;&a;">]><rss><item><title>&b;</title></item></rss>"#;
        assert!(entries(bomb).is_err());
    }

    #[test]
    fn an_old_encoding_is_read_as_the_feed_or_its_server_names_it() {
        let bytes = b"<?xml version='1.0' encoding='ISO-8859-1'?><rss><item><title>M\xfcller</title></item></rss>";
        assert_eq!(entries(&decoded(bytes, None)).unwrap()[0]["title"], "Müller");
        let bare = b"<rss><item><title>M\xfcller</title></item></rss>";
        let named = charset("text/xml; charset=\"ISO-8859-1\"");
        assert_eq!(entries(&decoded(bare, named)).unwrap()[0]["title"], "Müller");
    }
}
