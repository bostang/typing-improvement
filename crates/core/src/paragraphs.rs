//! Multi-line practice: everyday documents laid out in lines and paragraphs
//! (emails, notes, lists, recipes, short stories), and a drill of short lines of
//! common words, so pressing Enter becomes part of your rhythm.

use serde::{Deserialize, Serialize};

use crate::drills::Drill;
use crate::rng::Rng;
use crate::text::{normalize_lines, LineMode};
use crate::words;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParagraphStyle {
    #[default]
    Documents,
    Lines,
}

impl ParagraphStyle {
    pub const ALL: [ParagraphStyle; 2] = [ParagraphStyle::Documents, ParagraphStyle::Lines];

    pub fn label(self) -> &'static str {
        match self {
            ParagraphStyle::Documents => "Everyday documents",
            ParagraphStyle::Lines => "Line-break drill",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            ParagraphStyle::Documents => {
                "Emails, notes, lists, recipes and short stories, laid out in lines and paragraphs as you would write them."
            }
            ParagraphStyle::Lines => {
                "Common words in short lines, with a blank line between paragraphs, so Enter becomes part of your rhythm."
            }
        }
    }
}

/// A multi-line text to type.
pub struct Document {
    pub title: &'static str,
    pub text: &'static str,
}

pub fn documents() -> &'static [Document] {
    DOCUMENTS
}

/// A random document, never the one titled `avoid` (the one just typed) when
/// there is a choice.
pub fn document_drill(rng: &mut Rng, avoid: &str) -> Drill {
    let list = documents();
    let mut i = rng.below(list.len());
    if list.len() > 1 && list[i].title == avoid {
        i = (i + 1 + rng.below(list.len() - 1)) % list.len();
    }
    let doc = &list[i];
    let text = normalize_lines(doc.text, LineMode::Prose);
    let breaks = text.matches('\n').count();
    Drill {
        title: doc.title.into(),
        focus: format!("{breaks} line breaks · press Enter at every ↵"),
        text,
    }
}

fn capitalize(w: &str) -> String {
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
        None => String::new(),
    }
}

/// About `n_words` common words in lines of 3 to 7 words, grouped into
/// paragraphs of 3 to 5 lines: each line starts with a capital and each
/// paragraph ends with a full stop.
pub fn line_drill(rng: &mut Rng, n_words: usize) -> Drill {
    let top = words::top(200);
    let mut paragraphs: Vec<Vec<String>> = vec![Vec::new()];
    let mut count = 0;
    while count < n_words {
        let len = (3 + rng.below(5)).min(n_words - count).max(1);
        let mut line: Vec<&str> = Vec::with_capacity(len);
        while line.len() < len {
            let w = top[rng.below(top.len())];
            if line.last() != Some(&w) {
                line.push(w);
            }
        }
        count += len;
        let mut text = line.join(" ");
        text = capitalize(&text);
        let current = paragraphs.last_mut().expect("there is always a paragraph");
        current.push(text);
        // A new paragraph only when enough words are left for two more lines.
        let room = n_words.saturating_sub(count) >= 8;
        if room && (current.len() >= 5 || (current.len() >= 3 && rng.chance(0.45))) {
            paragraphs.push(Vec::new());
        }
    }
    let text = paragraphs
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(|p| p.join("\n") + ".")
        .collect::<Vec<_>>()
        .join("\n\n");
    Drill {
        title: "Line-break drill".into(),
        focus: "Short lines: press Enter at the end of each one, twice between paragraphs".into(),
        text,
    }
}

const DOCUMENTS: &[Document] = &[
    Document {
        title: "Email: moving a meeting",
        text: "
Hi Priya,

Could we move Thursday's planning meeting to Friday at 10:30? The supplier call ran over, and I would rather give your budget review the full hour it deserves.

If Friday does not work, Monday afternoon is wide open for me. Send whichever time suits you and I will update the invite.

Thanks,
Daniel
",
    },
    Document {
        title: "Meeting notes",
        text: "
Project sync - notes

Attendees: Mara, Tom, Lena, Jun
Decisions:
- Ship the beta to 50 testers next Tuesday.
- Keep the old export button until June.
- Tom owns the release checklist.

Open questions:
- Do we need a second translator for the German build?
- Who reviews the new onboarding copy?

Next sync: Monday at 9:00.
",
    },
    Document {
        title: "Recipe: weeknight lemon pasta",
        text: "
Weeknight Lemon Pasta

Serves 2. Ready in 20 minutes.

1. Boil 200 g of spaghetti in well-salted water.
2. Warm 3 tablespoons of olive oil with 2 sliced garlic cloves.
3. Add the zest and juice of 1 lemon, then a ladle of pasta water.
4. Toss the drained pasta in the pan with a handful of parmesan.
5. Finish with black pepper and torn basil.

Tip: keep a cup of pasta water. It rescues a sauce that has gone dry.
",
    },
    Document {
        title: "Story: the lighthouse notebook",
        text: "
The Lighthouse Notebook

Every evening, Ines wrote three lines in a notebook by the lamp. The first was the weather. The second was the number of ships she had counted. The third was something she had noticed for the first time.

After eleven years, the first two lines looked almost the same from page to page. The third line never repeated.

When the harbor replaced her with an automatic light, she left the notebook on the shelf. The new technician read it during his first storm and started a page of his own.
",
    },
    Document {
        title: "Letter: job application",
        text: "
Dear Hiring Team,

I am writing to apply for the Data Analyst role posted on your careers page. For the past three years I have built weekly sales reports for a regional retailer, cutting the time they take from two days to four hours.

I enjoy turning messy spreadsheets into clear answers, and I would welcome the chance to do that for your operations team.

Kind regards,
Sam Okafor
",
    },
    Document {
        title: "Travel plan: four days in Lisbon",
        text: "
Lisbon - day by day

Friday
Land at 14:20, check in, walk the Alfama in the evening.

Saturday
Morning tram, lunch at the market, sunset at the viewpoint.

Sunday
Day trip to Sintra. Buy the 9:10 train tickets the night before.

Monday
Pack, coffee by the river, at the airport by 11:00.
",
    },
    Document {
        title: "Product description: daypack",
        text: "
Trailhead 30 Daypack

Built for long days that start before sunrise. The pack holds 30 liters and weighs just 820 grams.

Features:
Padded sleeve that fits a 15-inch laptop
Two side pockets for bottles up to 1 liter
Rain cover tucked into the base
Lifetime warranty on zips and seams
",
    },
    Document {
        title: "Journal: a slow Sunday",
        text: "
Sunday, early

Slept well for the first time in a week. I think the change was simple: no screens after ten, and the window open a crack.

Today I want to finish the chapter I keep circling, call Grandma, and cook something that takes longer than twenty minutes.

Small days are still good days.
",
    },
    Document {
        title: "How-to: reset the office printer",
        text: "
How to reset the office printer

1. Turn the printer off with the switch on the back.
2. Wait 30 seconds, then turn it on again.
3. When the screen says Ready, open Settings and choose Network.
4. Select Reconnect and enter the Wi-Fi password from the card on the wall.
5. Print a test page to check that it works.

If the light keeps blinking orange, call the help desk on extension 4410.
",
    },
    Document {
        title: "Notice: kitchen closed",
        text: "
Office notice

The kitchen will be closed on Wednesday while the new dishwasher is installed. Please take your lunch boxes home on Tuesday evening.

Coffee will still be available on the second floor.

Thank you for your patience,
Facilities
",
    },
    Document {
        title: "Essay: why slow practice works",
        text: "
Why slow practice works

When you practise slowly, your hands find each key on purpose instead of by luck. Every clean repetition makes the next one a little easier.

Speed comes later, almost by itself. Push it too early and you mostly rehearse your mistakes.

So slow down, stay accurate, and let the pace rise on its own.
",
    },
    Document {
        title: "List: Saturday errands",
        text: "
Saturday errands

Pharmacy: pick up the prescription before noon
Hardware store: 2 hinges, wood glue, a box of screws
Library: return three books, renew the cookbook
Bakery: sourdough and something for Sunday breakfast
Call the plumber about the kitchen tap
",
    },
    Document {
        title: "Note: thank you",
        text: "
Dear Ms. Alvarez,

Thank you for the extra time you gave us after class this term. Your notes on my essay showed me what clear writing actually looks like.

I passed the exam, and I am already reading ahead for next year.

With gratitude,
Leo
",
    },
    Document {
        title: "Poem: morning routine",
        text: "
Morning Routine

Kettle on, window open,
the street still blue and quiet.
Two slices of toast,
one page of a book,
and a list of three small things.
By eight the light is gold,
and the day has a shape.
",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_are_typeable_and_already_normalised() {
        assert!(documents().len() >= 12);
        for d in documents() {
            let text = normalize_lines(d.text, LineMode::Prose);
            assert!(text.is_ascii(), "{}", d.title);
            assert_eq!(text, d.text.trim_matches('\n'), "{}", d.title);
            assert!(text.lines().count() >= 5, "{}", d.title);
            assert!(text.contains("\n\n"), "{}: no paragraph break", d.title);
        }
    }

    #[test]
    fn line_drill_has_short_capitalised_lines_and_paragraphs() {
        for seed in 0..50 {
            let mut rng = Rng::new(seed);
            let d = line_drill(&mut rng, 60);
            assert_eq!(d.text.split_whitespace().count(), 60, "{}", d.text);
            assert_eq!(normalize_lines(&d.text, LineMode::Prose), d.text);
            assert!(d.text.ends_with('.'));
            for para in d.text.split("\n\n") {
                assert!(para.lines().count() <= 7, "{para}");
                assert!(para.split_whitespace().count() >= 3, "{para}");
            }
            for line in d.text.lines().filter(|l| !l.is_empty()) {
                let n = line.split(' ').count();
                assert!((1..=7).contains(&n), "{line}");
                assert!(line.starts_with(|c: char| c.is_ascii_uppercase()), "{line}");
            }
        }
    }

    #[test]
    fn picks_a_different_document_next_time() {
        let mut rng = Rng::new(4);
        let first = document_drill(&mut rng, "");
        for _ in 0..30 {
            assert_ne!(document_drill(&mut rng, &first.title).title, first.title);
        }
    }
}
