# Practice content

Everything the offline practice modes type comes from the JSON files in this folder:
word lists, documents, code snippets, and the templates that generate Excel formulas
and numbers. Edit a file, then run

```bash
cargo test -p typing-core
```

The tests read every file, fill in every template many times, and check the rules
below, so a mistake shows up there with the file and template it came from. The
files are built into the app (`include_str!`), so rebuild it (or let `trunk serve`
rebuild) to see the change.

| File | Practice mode | What it holds |
| --- | --- | --- |
| `words.json` | Drills, Paragraphs (short lines) | `common`: lines of space-separated words, most common first (repeats are ignored). `contractions`: words with an apostrophe. `operators`: mixed into drills when `=` is a weak key. |
| `paragraphs.json` | Paragraphs | `documents`: `{"title": ..., "text": [lines]}`. An empty line (`""`) starts a new paragraph. |
| `code/<language>.json` | Code | `language` (the label shown in the app) and `snippets`: `{"title": ..., "code": [lines]}`. |
| `excel.json` | Excel | `lists`, `tables`, and formula templates per level: `basic`, `intermediate`, `advanced`. |
| `numbers.json` | Numbers | `lists`, and templates for `sentences` and data-entry `records` (one record per line). |

`about` at the top of a file is a note for people; the app ignores it.

## Rules the tests check

- Plain ASCII: straight quotes (`'` and `"`), no tabs, no spaces at the end of a line.
- Documents: at least 5 lines and at least one paragraph break; one empty line
  between paragraphs, never two.
- Code: at least 8 snippets per language and 5 lines per snippet, at most 64
  characters per line, indentation in steps of 4 spaces (2 for HTML/XML).
  Indentation is part of the snippet; the app fills it in after Enter, so it isn't
  typed.
- Excel: every formula starts with `=`, has balanced brackets and quotes, no spaces
  outside quotes, and at most 90 characters. Each level needs at least 10 templates.
- Numbers: every sentence ends with `.`, and every sentence and record holds a digit.

## Templates

A template is text with `{...}` placeholders that are filled in each time, so every
set is new:

```json
"=COUNTIF({range()},\">{int(1, 40) * 25}\")"
```

can come out as `=COUNTIF(E4:E102,">125")`. Inside JSON strings `"` is written `\"`.
Write `{{` and `}}` for a literal brace.

A placeholder holds an expression:

| Expression | Example | Result |
| --- | --- | --- |
| Whole numbers and decimals | `{12}`, `{0.5}` | `12`, `0.5` |
| Arithmetic with `+ - * / %` and brackets | `{(2 + 3) * 4}` | `20` |
| Division of whole numbers drops the remainder | `{7 / 2}`, `{7 % 2}` | `3`, `1` |
| A decimal anywhere gives a decimal | `{30 / 4.0}` | `7.5` |
| Text in single quotes; `+` joins text | `{'Q' + 4}` | `Q4` |
| A random whole number from `lo` to `hi` | `{int(1, 6)}` | `1` to `6` |
| One of several values (only that one is worked out) | `{pick('A', 'B', 'C')}` | `A`, `B` or `C` |
| One item from a list in the same file | `{pick(months)}` | `March` |
| A number padded with zeros | `{pad(7, 2)}` | `07` |

### Shared values

To use one value in several places, or to work one value out from another, give the
template a `let` list. Each entry is `name = expression`, evaluated in order:

```json
{
  "let": ["qty = int(2, 48)", "price = int(150, 4999)"],
  "text": "We ordered {qty} boxes at ${money(price)} each, so the total came to ${money(price * qty)}."
}
```

### Lists

A file's `lists` hold text and numbers for `pick(name)`:

```json
"lists": { "months": ["January", "February"], "area_codes": [202, 212] }
```

### Excel functions

Within one formula every `cell()` is on the same row, every `range()` covers the same
rows, and each new cell, range or column uses a different column (A to H), the way
real formulas look:

| Function | Example |
| --- | --- |
| `cell()` | `C14` |
| `range()` | `C2:C41` |
| `col()` | `C` |
| `row()` | `14`, the row `cell()` uses |
| `first()`, `last()` | `2`, `41`, the rows `range()` covers |
| `table('name')`, `table('amount')`, `table('category')`, `table('value')` | `Sales`, `Amount`, `Region`, `East`: one table from `tables` per formula |

### Number functions

| Function | Example |
| --- | --- |
| `money(cents)` | `money(128450)` gives `1,284.50` |
| `grouped(n)` | `grouped(98000)` gives `98,000` |
| `race_time(seconds)` | `race_time(3725)` gives `1:02:05`, `race_time(330)` gives `5:30` |
| `clock(from, to)` | a time from `from:00` to `to:55` in 5-minute steps, such as `9:35` |
| `date()` | `2026-04-17`, sometimes `04/17/2026` |
| `phone()` | `(415) 555-0123`, with an area code from the list `area_codes` |
