//! How each game is played, for the Help panel. The status-bar font only has
//! capitals, digits and a little punctuation, so keep to those.

use crate::game::Kind;

/// Headed paragraphs describing `kind`.
pub fn rules(kind: Kind) -> &'static [(&'static str, &'static str)] {
    match kind {
        Kind::Klondike => &[
            ("Goal", "Move all 52 cards to the four foundations at the top right, building each suit up from Ace to King."),
            (
                "Columns",
                "Build down in alternating colours, such as a red 6 on a black 7. A face-up card moves together with \
                 the cards on top of it. Only a King, or a stack starting with one, can go into an empty column. A \
                 face-down card turns over when it is uncovered.",
            ),
            (
                "Stock",
                "Click the stock to deal cards onto the waste, three at a time or one at a time (F3 switches and \
                 deals again). The top waste card can be played. Click the empty stock to turn the waste \
                 over. With both empty, the rest go home by themselves.",
            ),
            (
                "Scoring",
                "Waste to column 5, card to a foundation 10, turning a card over 5, foundation back to a column -15. \
                 Going through the waste again costs 20 in draw-three or 100 in draw-one, and 2 points go every 10 \
                 seconds. A win earns a time bonus.",
            ),
            (
                "Shortcuts",
                "Double-click a card to send it to a foundation. Right-click or press A to send every card that can \
                 go. Ctrl+Z undoes, R starts the same deal over, F2 deals a new game.",
            ),
        ],
        Kind::FreeCell => &[
            ("Goal", "Move all 52 cards to the four foundations at the top right, building each suit up from Ace to King."),
            (
                "Columns",
                "Every card is dealt face up. Build down in alternating colours, such as a red 6 on a black 7. Any card \
                 can go into an empty column.",
            ),
            (
                "Free cells",
                "The four cells at the top left each hold one card, to get it out of the way. Double-click a card to \
                 send it to a foundation, or to a free cell if it can't go home.",
            ),
            (
                "Moving stacks",
                "Cards really move one at a time, but an ordered stack moves in one go if there are enough free cells \
                 and empty columns to move it card by card: free cells + 1, doubled for each empty column.",
            ),
            (
                "Tips",
                "Cards no other card could still need go to the foundations by themselves. Nearly every deal can be \
                 won, so plan ahead and keep the cells free. Ctrl+Z undoes, R starts the same deal over.",
            ),
        ],
        Kind::Spider => &[
            (
                "Goal",
                "Clear the table by building eight runs from King down to Ace, each in a single suit. A finished run \
                 leaves the table by itself. Two decks are used, in 1, 2 or 4 suits (F3 switches and deals again).",
            ),
            (
                "Columns",
                "Any card can go on a card one higher, whatever its suit, and any card or run can go into an empty \
                 column. Only a run of one suit, such as 9 8 7 of hearts, can be moved together. A face-down card \
                 turns over when it is uncovered.",
            ),
            (
                "Stock",
                "Click the stock at the top right to deal one card onto every column. Each stack there is one deal. \
                 You can only deal when no column is empty.",
            ),
            ("Scoring", "You start with 500 points, lose 1 for every move or deal, and gain 100 for every finished run."),
            (
                "Shortcuts",
                "Double-click a card to move it and the cards on it to the best column: onto the same suit if \
                 possible. Ctrl+Z undoes, R starts the same deal over, F2 deals a new game.",
            ),
        ],
        Kind::Yukon => &[
            ("Goal", "Move all 52 cards to the four foundations at the top right, building each suit up from Ace to King."),
            (
                "Columns",
                "Build down in alternating colours, such as a red 6 on a black 7. Unlike Klondike, any face-up card \
                 can be moved, together with every card on top of it, even if those are not in order. Only a King can \
                 go into an empty column. A face-down card turns over when it is uncovered.",
            ),
            ("Deal", "All the cards are dealt at the start: there is no stock. Dig out the face-down cards as early as you can."),
            ("Scoring", "As in Klondike: card to a foundation 10, turning a card over 5, foundation back to a column -15."),
            (
                "Shortcuts",
                "Double-click a card to send it to a foundation. Right-click or press A to send every card that can \
                 go. Ctrl+Z undoes, R starts the same deal over, F2 deals a new game.",
            ),
        ],
    }
}

/// Break `text` into lines of at most `max` characters.
pub fn wrap(text: &str, max: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.len() + 1 + word.len() > max {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_and_uses_only_font_characters() {
        assert_eq!(wrap("one two three four", 9), ["one two", "three", "four"]);
        let known = |c: char| c == ' ' || crate::font::glyph(c) != crate::font::glyph('\u{1}');
        for k in Kind::ALL {
            for (head, body) in rules(k) {
                for c in head.chars().chain(body.chars()) {
                    assert!(known(c), "{k:?}: no glyph for {c:?}");
                }
            }
        }
    }
}
