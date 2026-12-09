# Using Typing Coach

A tour of what the app does and how to get the most out of it. For starting and stopping the app, see [running.md](running.md).

## The pages

The header has four pages (**Practice**, **Insights**, **Library**, **Settings**), a pill showing what AI passages have cost so far, a theme switch (auto, light, dark) and **Sign out**.

## Practice

Pick something to type from one of the tabs, then just start typing. The timer starts with your first key. The first four tabs are prose; the next four practise other kinds of typing, and **♾️ Endless** keeps going until you stop.

| Tab | What it gives you |
|---|---|
| **✨ Claude passage** or **✨ Gemini passage** | A new passage written for you. Choose a category (15 topics, or **Your topic** for anything you type in), a length (about 50, 100 or 180 words) and a difficulty (easy, normal, hard), then **Generate passage**. The tab is named after whoever writes passages (see [Settings](#settings)). |
| **🎯 Smart drills** | Practice built offline from your own statistics, no AI needed: **Weak keys** (real words packed with your weakest keys), **Problem words** (words you recently missed or slowed down on), **Word bank** (your saved words, shuffled) and **Common words** (the 200 most common English words, a good warm-up). |
| **📚 Saved** | Passages from your library, with your best speed on each. |
| **✏️ Your text** | Paste anything you want to type (an article, a quote, notes to memorise). Tick **Save to library** to keep it, and **Keep line breaks** to type its line breaks with Enter. |
| **📊 Excel** | Spreadsheet formulas, one per line, each confirmed with Enter as in a cell. **Basic** (arithmetic, SUM, AVERAGE, ROUND, text functions), **Intermediate** (IF, COUNTIF, SUMIF, VLOOKUP, IFERROR, TEXT, `$B$2` references) or **Advanced** (nested IF with AND/OR, INDEX/MATCH, XLOOKUP, SUMIFS, LET, FILTER, table references). Cells, ranges and criteria are random, so every set is new. |
| **💻 Code** | Short, real snippets in **Java**, **C++**, **Python**, **Rust** or **HTML/XML**. Press Enter at the end of each line; the indentation of the next line is filled in for you, as in an editor. **Paste your own code** practises any snippet you like. |
| **🔢 Numbers** | **In sentences** (times, prices, dates, phone numbers), **Digit groups** (more of the digits you miss or hesitate on) or **Data entry** (dates, IDs, amounts and percentages, one record per line). The length follows **Words per drill**. |
| **📄 Paragraphs** | **Everyday documents** (emails, notes, lists, recipes, a story, a poem) laid out in lines and paragraphs, or a **Line-break drill** of common words in short lines. Press Enter at every line break, twice between paragraphs. |
| **♾️ Endless** | Text that never runs out, for building endurance or typing while you listen to a podcast: **Common words** (lower case, little to think about), **Weak keys** (words built around the keys you miss or hesitate on) or **Documents** (one after another, with Enter). See [Endless practice](#endless-practice). |

The words, documents and code snippets, and the templates that make Excel formulas and numbers, are JSON files in `crates/core/templates/`. Its [README](../crates/core/templates/README.md) explains how to add your own.

**Target my weak spots** (on the passage tab) asks the AI to work your weakest keys, tricky letter pairs, problem words and a few word-bank words into the passage. The line under it shows what it will target.

### While you type

- **Stop on mistakes** (the default): the cursor only moves when you press the right key. This builds accuracy and gives the cleanest data about each key.
- **Keep going** (choose it in Settings): wrong characters are accepted and shown in red. Fix them with **Backspace**; **Ctrl+Backspace** deletes a whole word.
- **Esc** restarts the current text, during typing or on the results screen. In endless practice it stops the session instead.
- **Enter** types a line break wherever the text shows **↵** (only texts with line breaks use it). In code, the next line's indentation is filled in for you; with **Keep going**, **Backspace** at the start of a line removes that indentation together with the line break.
- Words from code, formulas and bare numbers don't count as problem words, so they never end up in your drills or AI passages. The keys you miss (brackets, `=`, `$`, Enter and so on) still count.
- Live speed shows while you type, unless you turn it off in Settings.

### Results

After each text you see your speed (with a badge for a new personal best), accuracy, raw speed (before mistakes are taken off), consistency, time, mistakes and characters. Below that:

- **Retry (Esc)** types the same text again.
- **Practise my mistakes** builds a drill from the keys and words you just missed.
- **Next passage**, **New drill**, **Next snippet**, **New formulas** and so on continue with the same kind of text.
- **☆ Save** keeps an AI passage in your library.
- AI passages end with a one-line takeaway and, where it applies, the source the idea comes from.
- **Words to work on** lists the words you mistyped (✗) or typed slowly (◷) in this run. Press **+** to keep one in your word bank.

### Endless practice

Endless practice is for long sessions: the text keeps coming for as long as you type.

- The big clock shows your **typing time**; it moves as you type. Stop for more than 5 seconds and it says *paused*: that whole break is left out, so a sip of coffee or a gripping moment in the podcast doesn't count against you. The time spent in breaks shows next to it.
- **wpm now** is your speed over the last minute of typing; **average** is your speed over the whole session. Below the text, a small chart builds up your speed through the session, one point for every stretch of typing.
- Press **Stop** or **Esc** when you're done. The session ends at your last whole word.

The results add an **Endurance** card: whether you slowed down, held steady or sped up, your speed and accuracy in the first and last fifth of the session, your fastest stretch, and how long you kept up at least 90% of your opening pace. The chart shows your speed in each stretch of typing (15 seconds each in a short session, up to 10 minutes in a very long one) against a dashed line at your opening pace. Type for at least a minute to get the card.

Endless sessions count like any other: they appear in your history and update your weak keys and problem words.

## Insights

Your progress over time, from every session you've typed:

- **What to work on**: your weakest keys, tricky letter pairs, words that trip you up and common mix-ups (for example typing `r` when you meant `e`), ranked by mistakes and hesitation, with recent typing counting most. Buttons start a weak-keys drill, a problem-words drill or a targeted AI passage.
- **Speed per session** and **Accuracy per session** charts.
- **Keyboard heatmap**: which keys you miss most (assumes a US QWERTY layout).
- **Mistakes by finger** and **Mistakes by character type** (lowercase letters, capitals, digits, punctuation and symbols, the space bar, Enter). The heatmap's Enter key fills in once you've typed texts with line breaks; if Enter becomes a weak key, weak-key drills break into short lines.
- **Recent sessions**: a table of your last sessions.

A key or letter pair only counts as weak when it is clearly worse than your own average, so the list stays short and useful. It needs a few sessions of data before it says much.

## Library

- **Passages**: everything you've saved, searchable by title, text and takeaway, and sortable (for example least practised first). Each shows how often you've typed it and your best speed and accuracy. Practise any of them, or delete them.
- **Word bank**: words you want to master. Add them here, from your results, or from Insights. **Practise word bank** starts a drill; **Use in AI passages** turns on "Target my weak spots" so new passages include a few of them.

## Settings

### Passage writer

- **Who writes**: Claude or Gemini. Each shows whether the server has its key. If the server has only one key, the app picks that one for you.
- **API key**: whether the server has the chosen provider's key, and a free **Check key** button. If there's no key, it shows exactly what to add to `.env`.
- **Model**: the models for the chosen provider, with their prices.
- **Effort** (Claude) or **Thinking** (Gemini): how much the model thinks before writing. Low is quick, cheap and plenty for short passages.
- **Caching**: for Claude, a 5-minute or 1-hour prompt cache; Gemini caches automatically. A rough cost per passage is shown underneath.

[ai-providers.md](ai-providers.md) explains the models, prices and caching in detail.

### Usage and cache savings

How many passages were generated, how many were served from cache, what they cost and what caching saved, plus token counts and details of the last passage. Figures are at list prices; the Claude Console and Google AI Studio show what you're actually billed. **Reset counters** zeroes them (the server keeps its log of past calls).

### Typing

- **Mistakes**: stop on mistakes, or keep going (applies from the next text).
- **Show live speed while typing**.
- **Words per drill**: 10 to 200 (default 40). Number practice and the line-break drill use it too.

### Your data

- **Export backup** downloads a JSON file with your full history, library, settings and usage. **Import backup** restores one.
- **Reset statistics** and **Clear library** start those parts over.

See [data-and-security.md](data-and-security.md) for backups.

### Account

Sign out, **Sign out everywhere** (ends every other session too), and change your password.

## Tips

- Start each sitting with a **Common words** drill to warm up, then switch to passages.
- Leave **Stop on mistakes** on until your accuracy is steadily above about 95%. Speed follows accuracy.
- Use **Practise my mistakes** straight after a rough run, while the mistakes are fresh.
- With Claude, type passages back to back (or pick the 1-hour cache) so later passages read the cached instructions cheaply.
- Save passages you liked; re-typing a good text is a fine way to remember its idea.
