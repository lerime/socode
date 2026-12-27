//! What is open in the app as `@` mentions: a browser tab (`@browser:<id>`),
//! a terminal or run tab (`@terminal:<id>`), and a sprint card dragged into
//! the composer. A mention is only a reference: what it stands for is written
//! under the message when it is sent, and the agent reads the rest with its
//! own tools. The `:` keeps the tokens apart from project paths.
use crate::terminal::Terminal;
use gpui::{App, WeakEntity};
use socode_core::code::run::{RunId, RunState};
use std::rc::Rc;

pub(crate) const PAGE: &str = "browser:";
pub(crate) const TERMINAL: &str = "terminal:";
/// The most of a shell's output a message carries.
const OUTPUT_LINES: usize = 80;
const OUTPUT_CHARS: usize = 8_000;

/// Lists what a chat can mention, as the window that shows it has it now.
pub(crate) type Source = Rc<dyn Fn(&App) -> Vec<OpenMention>>;

#[derive(Clone)]
pub(crate) enum Target {
    /// A browser tab, by its pane, which is also its page id for agents.
    Page {
        pane: i64,
        url: String,
        /// The chat's browser tools may use the page.
        reachable: bool,
    },
    Terminal {
        terminal: WeakEntity<Terminal>,
        cwd: String,
        run: Option<RunId>,
    },
    Card,
}

#[derive(Clone)]
pub(crate) struct OpenMention {
    /// With its `@`.
    pub token: String,
    pub title: String,
    pub target: Target,
}

impl OpenMention {
    pub(crate) fn page(pane: i64, title: String, url: String, reachable: bool) -> Self {
        let host = url::Url::parse(&url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned));
        let host = slug(host.as_deref().unwrap_or("").trim_start_matches("www."));
        let name = if host.is_empty() { "tab" } else { &host };
        Self {
            token: format!("@{PAGE}{name}-{}", pane.unsigned_abs()),
            title,
            target: Target::Page {
                pane,
                url,
                reachable,
            },
        }
    }

    pub(crate) fn terminal(
        terminal: &gpui::Entity<Terminal>,
        run: Option<RunId>,
        cx: &App,
    ) -> Self {
        let tab = terminal.read(cx);
        let title = if tab.title.is_empty() {
            "Terminal".to_owned()
        } else {
            tab.title.clone()
        };
        let name = slug(title.split_whitespace().next().unwrap_or(""));
        let name = if name.is_empty() { "tab" } else { &name };
        // The low half of an entity's id is its slot: short, and no two live
        // terminals share it.
        let slot = terminal.entity_id().as_u64() & 0xffff_ffff;
        Self {
            token: format!("@{TERMINAL}{name}-{slot}"),
            target: Target::Terminal {
                terminal: terminal.downgrade(),
                cwd: tab.cwd.clone(),
                run,
            },
            title,
        }
    }

    pub(crate) fn card(id: &str, title: &str) -> Self {
        Self {
            token: format!("@sprint/{id}"),
            title: title.to_owned(),
            target: Target::Card,
        }
    }

    /// The second line of its row in the `@` menu.
    pub(crate) fn detail(&self) -> String {
        match &self.target {
            Target::Page { url, .. } => url.clone(),
            Target::Terminal { cwd, run, .. } => match run {
                Some(run) => format!("Run {} · {cwd}", run.0),
                None => cwd.clone(),
            },
            Target::Card => String::new(),
        }
    }

    /// What the agent is told the mention is.
    fn describe(&self, cx: &App) -> String {
        let title = one_line(&self.title);
        match &self.target {
            Target::Page {
                pane,
                url,
                reachable,
            } => {
                let url = one_line(url);
                let how = if *reachable {
                    format!(
                        "page id {pane} for the socode_browser tools; read it with them if you need its content"
                    )
                } else {
                    "not one of this session's pages, so the socode_browser tools need its address"
                        .to_owned()
                };
                format!("- {}: browser tab \"{title}\" {url} ({how})", self.token)
            }
            Target::Terminal { terminal, cwd, run } => {
                let head = format!("- {}: terminal \"{title}\" in {cwd}", self.token);
                if let Some(run) = run {
                    let state = (socode_core::code::services::services().runs().get(*run))
                        .map_or("closed", |info| state_label(info.state));
                    return format!(
                        "{head} (run {}, {state}; read its output with the socode_code tool run_output)",
                        run.0
                    );
                }
                let Some(terminal) = terminal.upgrade() else {
                    return format!("{head} (closed since)");
                };
                let terminal = terminal.read(cx);
                let state = match &terminal.foreground {
                    Some(command) => format!("running {}", one_line(command)),
                    None => "at its prompt".to_owned(),
                };
                let output = quoted_tail(&terminal.plugin_screen(OUTPUT_LINES).lines);
                if output.is_empty() {
                    return format!("{head} ({state}; no output yet)");
                }
                format!("{head} ({state}). The end of its output, as data:\n{output}")
            }
            Target::Card => format!("- {}: sprint card \"{title}\"", self.token),
        }
    }
}

fn state_label(state: RunState) -> &'static str {
    if state.is_running() {
        "running"
    } else {
        "ended"
    }
}

/// Under `text`, what each of `mentions` it names is.
pub(crate) fn describe<'a>(
    named_in: &str,
    text: String,
    mentions: impl Iterator<Item = &'a OpenMention>,
    cx: &App,
) -> String {
    let lines: Vec<_> = mentions
        .filter(|mention| names(named_in, &mention.token))
        .map(|mention| mention.describe(cx))
        .collect();
    if lines.is_empty() {
        return text;
    }
    format!(
        "{text}\n\nOpen in SOCode, mentioned above:\n{}",
        lines.join("\n")
    )
}

/// Whether `text` names `token` as a word, outside quoted lines.
fn names(text: &str, token: &str) -> bool {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('>'))
        .any(|line| {
            line.match_indices(token).any(|(start, _)| {
                let before = line[..start].chars().next_back();
                let after = line[start + token.len()..].chars().next();
                before.is_none_or(|c| c.is_whitespace() || "([{".contains(c))
                    && after.is_none_or(|c| c.is_whitespace() || ")]}.!?;:,".contains(c))
            })
        })
}

/// The end of a terminal's output as a quote, so nothing in it reads as a
/// mention or a command of the user's.
fn quoted_tail(lines: &[String]) -> String {
    let mut left = OUTPUT_CHARS;
    let mut kept: Vec<String> = Vec::new();
    for line in lines.iter().rev() {
        let count = line.chars().count() + 1;
        if count > left {
            break;
        }
        left -= count;
        kept.push(format!("> {line}"));
    }
    kept.reverse();
    let start = (kept.iter().position(|line| line != "> ")).unwrap_or(kept.len());
    kept.split_off(start).join("\n")
}

/// A page or a program chose it: one short line, no quotes to close.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '"' => '\'',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(500)
        .collect()
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().take(32) {
        if c.is_ascii_alphanumeric() || c == '.' {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches(['-', '.']).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_named_by_its_host_and_pane() {
        let named = |url: &str| OpenMention::page(-17, "T".into(), url.into(), true).token;
        assert_eq!(
            named("https://www.github.com/a/b"),
            "@browser:github.com-17"
        );
        assert_eq!(named("http://localhost:3000/"), "@browser:localhost-17");
        assert_eq!(named(""), "@browser:tab-17");
    }

    #[test]
    fn a_token_counts_only_as_a_whole_word_outside_quotes() {
        let token = "@browser:a.test-1";
        assert!(names("See @browser:a.test-1, please", token));
        assert!(names("(@browser:a.test-1)", token));
        assert!(!names("See @browser:a.test-12", token));
        assert!(!names("> @browser:a.test-1", token));
    }

    #[test]
    fn output_is_quoted_and_keeps_its_end() {
        let lines = ["".to_owned(), "one".into(), "@two".into()];
        assert_eq!(quoted_tail(&lines), "> one\n> @two");
        let long = vec!["x".repeat(OUTPUT_CHARS / 2); 5];
        assert_eq!(quoted_tail(&long).lines().count(), 1);
        assert_eq!(quoted_tail(&[]), "");
    }

    #[gpui::test]
    fn a_sent_message_says_what_a_page_is(cx: &mut gpui::TestAppContext) {
        let page = OpenMention::page(
            -4,
            "Say \"hi\"\nnow".into(),
            "https://a.test/x".into(),
            true,
        );
        cx.update(|cx| {
            let text = "Read @browser:a.test-4";
            let sent = describe(text, text.into(), [&page].into_iter(), cx);
            assert!(sent.starts_with(text));
            assert!(
                sent.contains(
                    "browser tab \"Say 'hi' now\" https://a.test/x (page id -4 for the socode_browser tools"
                ),
                "{sent}"
            );
            assert_eq!(describe("No", "No".into(), [&page].into_iter(), cx), "No");
        });
    }
}
