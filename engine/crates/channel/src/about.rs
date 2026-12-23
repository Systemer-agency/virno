//! [`About`]: what a channel tells agents and people about itself. These texts come with the channel, not with the program: a build mounts its channels and serves their texts, and a build without a channel does not mention it anywhere, neither in the transports of `api.prompt` nor in the guide for agents. By design, the open edition contains no feature of another edition and no description of one. The server takes the texts from the channels of its composition (`server::Composition::with_channel`).

/// What a channel says about itself to agents and people; [`About::NONE`] says nothing.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct About {
    /// The transport of `api.prompt {transport}` that the channel adds. The program itself offers
    /// only `HTTP`.
    pub prompt: Option<PromptWay>,
    /// The paragraph of the agent guide (`ledgerd api-docs`, the transport section) that explains
    /// how an agent connects through the channel: Markdown, Ukrainian, one paragraph. Empty if
    /// there is nothing to add.
    pub guide: &'static str,
}

impl About {
    /// A channel that says nothing about itself.
    pub const NONE: About = About {
        prompt: None,
        guide: "",
    };

    /// With the way of `api.prompt`.
    #[must_use]
    pub const fn prompt(mut self, way: PromptWay) -> About {
        self.prompt = Some(way);
        self
    }

    /// Sets the paragraph for the agent guide.
    #[must_use]
    pub const fn guide(mut self, text: &'static str) -> About {
        self.guide = text;
        self
    }
}

impl Default for About {
    fn default() -> About {
        About::NONE
    }
}

/// A transport of `api.prompt {transport}` added by a channel: the instructions for an agent that
/// reaches the API through the channel instead of sending JSON-RPC itself.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct PromptWay {
    /// The value of `transport`: capital Latin letters, digits and `_`, starting with a letter.
    /// `HTTP` is reserved for the program itself ([`PromptWay::code_problem`]).
    pub code: &'static str,
    /// What the way is, for the description of the param `transport`: one sentence, Ukrainian,
    /// without the code («агент працює через …»).
    pub hint: &'static str,
    /// The section «Як викликати» of the instruction: what the agent calls and how, for the
    /// program named by its argument (`api.overview.system.name`); Ukrainian, no heading.
    pub calling: fn(&str) -> String,
}

impl PromptWay {
    /// A way named `code`.
    pub const fn new(code: &'static str, hint: &'static str, calling: fn(&str) -> String) -> Self {
        PromptWay {
            code,
            hint,
            calling,
        }
    }

    /// Why the code cannot be a value of `transport`; `None` if it can.
    pub fn code_problem(&self) -> Option<String> {
        let code = self.code;
        let mut bytes = code.bytes();
        let ok = code != HTTP
            && code.len() <= 32
            && bytes.next().is_some_and(|b| b.is_ascii_uppercase())
            && bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        (!ok).then(|| {
            format!(
                "спосіб підключення «{code}» каналу має бути з великих латинських літер, цифр і «_», починатися з літери, до 32 символів, і не «{HTTP}»"
            )
        })
    }
}

/// The way of the program itself: the agent sends JSON-RPC over `POST /rpc`.
pub const HTTP: &str = "HTTP";

#[cfg(test)]
mod tests {
    use super::*;

    fn calling(_: &str) -> String {
        String::new()
    }

    #[test]
    fn a_way_is_a_code_of_capitals_other_than_http() {
        for good in ["X", "SSE", "WS_2"] {
            assert_eq!(
                PromptWay::new(good, "", calling).code_problem(),
                None,
                "{good}"
            );
        }
        let long: &'static str = "X".repeat(33).leak();
        for bad in ["", "HTTP", "sse", "2X", "_X", "X-Y", long] {
            assert!(
                PromptWay::new(bad, "", calling).code_problem().is_some(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_channel_says_nothing_by_default() {
        let none = About::default();
        assert!(none.prompt.is_none() && none.guide.is_empty());
        let about = About::NONE.guide("g");
        assert_eq!(about.guide, "g");
        assert!(about.prompt.is_none());
    }
}
