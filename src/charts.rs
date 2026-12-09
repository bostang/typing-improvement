//! Small, dependency-free charts.
//!
//! Plot geometry is SVG in a 0-100 box stretched to the container
//! (`preserveAspectRatio="none"` with non-scaling strokes); text, dots and the
//! hover layer are HTML positioned in percentages, so charts stay crisp at any width.

use std::collections::BTreeMap;

use leptos::html;
use leptos::prelude::*;
use typing_core::keyboard::{
    self, KeyDef, ENTER, ROW_BOTTOM, ROW_HOME, ROW_NUMBERS, ROW_TOP, SPACE,
};

// ---------------------------------------------------------------- line chart

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XKind {
    /// x is seconds since the start of a session.
    Seconds,
    /// x is a session number.
    Session,
}

impl XKind {
    fn tick(self, x: f64) -> String {
        match self {
            XKind::Seconds => fmt_secs(x),
            XKind::Session => format!("{}", x.round() as i64),
        }
    }

    fn hover(self, x: f64) -> String {
        match self {
            XKind::Seconds => format!("at {}", fmt_secs(x)),
            XKind::Session => format!("Session {}", x.round() as i64),
        }
    }

    fn header(self) -> &'static str {
        match self {
            XKind::Seconds => "Time",
            XKind::Session => "Session",
        }
    }
}

fn fmt_secs(s: f64) -> String {
    let s = s.round().max(0.0) as i64;
    if s >= 60 {
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

fn fmt_dec(v: f64, decimals: usize) -> String {
    format!("{v:.decimals$}")
}

fn with_unit(v: String, unit: &str) -> String {
    if unit == "%" {
        format!("{v}%")
    } else {
        format!("{v} {unit}")
    }
}

/// A "nice" step (1, 2, 2.5 or 5 × 10ⁿ) that splits `span` into about `parts`.
pub fn nice_step(span: f64, parts: f64) -> f64 {
    if !(span > 0.0 && span.is_finite()) {
        return 1.0;
    }
    let raw = span / parts;
    let mag = 10f64.powf(raw.log10().floor());
    let norm = raw / mag;
    let nice = if norm <= 1.0 {
        1.0
    } else if norm <= 2.0 {
        2.0
    } else if norm <= 2.5 {
        2.5
    } else if norm <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice * mag
}

fn ticks(lo: f64, hi: f64, step: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mut v = (lo / step).ceil() * step;
    while v <= hi + step * 1e-6 && out.len() < 50 {
        out.push(v);
        v += step;
    }
    out
}

fn nearest(xs: &[f64], x: f64) -> usize {
    let mut best = 0;
    let mut best_d = f64::INFINITY;
    for (i, &v) in xs.iter().enumerate() {
        let d = (v - x).abs();
        if d < best_d {
            best = i;
            best_d = d;
        }
    }
    best
}

/// Single-series line chart with a hover crosshair, a tooltip and a data table.
#[component]
pub fn LineChart(
    points: Vec<(f64, f64)>,
    x_kind: XKind,
    y_unit: &'static str,
    label: &'static str,
    /// x positions to mark with a small tick on the baseline (e.g. seconds with mistakes).
    #[prop(optional)]
    markers: Vec<f64>,
    /// Extra tooltip line per point.
    #[prop(optional)]
    notes: Vec<String>,
    /// Lowest value the y axis may start at (default: zero-based axis).
    #[prop(optional)]
    y_floor: Option<f64>,
    /// Upper bound for the y axis (e.g. 100 for percentages).
    #[prop(optional)]
    y_cap: Option<f64>,
    /// A dashed horizontal line to compare with, and its label (e.g. an earlier pace).
    #[prop(optional)]
    reference: Option<(f64, &'static str)>,
    #[prop(optional)] decimals: usize,
    #[prop(default = 180.0)] height: f64,
) -> impl IntoView {
    if points.is_empty() {
        return view! {
            <div class="chart-empty" style=format!("height:{height}px")>"Not enough data yet."</div>
        }
        .into_any();
    }
    let n = points.len();

    // x domain
    let first_x = points[0].0;
    let last_x = points[n - 1].0;
    let (x0, x1) = match x_kind {
        XKind::Seconds => (0.0, last_x.max(1.0)),
        XKind::Session if last_x > first_x => (first_x, last_x),
        XKind::Session => (first_x - 1.0, first_x + 1.0),
    };

    // y domain (the reference line stays in view)
    let (min_v, max_v) = points
        .iter()
        .map(|p| p.1)
        .chain(reference.map(|r| r.0))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        });
    let mut lo = match y_floor {
        Some(f) => min_v.min(f),
        None => 0.0,
    };
    let mut hi = max_v.max(lo + 1.0);
    let step = nice_step(hi - lo, 4.0);
    lo = (lo / step).floor() * step;
    hi = (hi / step).ceil() * step;
    if let Some(cap) = y_cap {
        if hi > cap && cap > lo {
            hi = cap;
        }
    }

    let xp = move |x: f64| (x - x0) / (x1 - x0) * 100.0;
    let yp = move |y: f64| (1.0 - (y - lo) / (hi - lo)) * 100.0;
    let xs: Vec<f64> = points.iter().map(|p| xp(p.0)).collect();
    let ys: Vec<f64> = points.iter().map(|p| yp(p.1)).collect();

    let path = xs
        .iter()
        .zip(&ys)
        .enumerate()
        .map(|(i, (x, y))| format!("{}{x:.2},{y:.2}", if i == 0 { "M" } else { "L" }))
        .collect::<Vec<_>>()
        .join(" ");

    let y_ticks = ticks(lo, hi, step);
    let tick_decimals = if step < 1.0 { 1 } else { 0 };
    let grid = y_ticks
        .iter()
        .map(|&v| {
            let y = format!("{:.2}", yp(v));
            let class = if (v - lo).abs() < step * 1e-6 { "chart-axis" } else { "chart-grid" };
            view! {
                <line class=class x1="0" x2="100" y1=y.clone() y2=y vector-effect="non-scaling-stroke"></line>
            }
        })
        .collect_view();
    let y_labels = y_ticks
        .iter()
        .map(|&v| {
            view! {
                <span class="chart-ylabel" style=format!("top:{:.2}%", yp(v))>{fmt_dec(v, tick_decimals)}</span>
            }
        })
        .collect_view();

    let x_ticks = if n == 1 {
        vec![first_x]
    } else {
        let mut s = nice_step(x1 - x0, 5.0).max(1.0);
        if x_kind == XKind::Session {
            s = s.round().max(1.0);
        }
        ticks(x0, x1, s)
    };
    let x_labels = x_ticks
        .iter()
        .map(|&v| {
            view! {
                <span class="chart-xlabel" style=format!("left:{:.2}%", xp(v))>{x_kind.tick(v)}</span>
            }
        })
        .collect_view();

    let reference_line = reference.map(|(v, text)| {
        let y = format!("{:.2}", yp(v));
        let label = format!("{text} {}", with_unit(fmt_dec(v, decimals), y_unit));
        (
            view! {
                <line class="chart-ref" x1="0" x2="100" y1=y.clone() y2=y vector-effect="non-scaling-stroke"></line>
            },
            view! {
                <span class="chart-ref-label" style=format!("top:{:.2}%", yp(v))>{label}</span>
            },
        )
    });
    let (reference_svg, reference_label) = match reference_line {
        Some((line, label)) => (Some(line), Some(label)),
        None => (None, None),
    };

    let marks = markers
        .iter()
        .map(|&m| view! { <span class="chart-mark" style=format!("left:{:.2}%", xp(m))></span> })
        .collect_view();

    let show_dots = n == 1 || (x_kind == XKind::Session && n <= 40);
    let dots = show_dots.then(|| {
        xs.iter()
            .zip(&ys)
            .map(|(x, y)| {
                view! { <span class="chart-dot" style=format!("left:{x:.2}%;top:{y:.2}%")></span> }
            })
            .collect_view()
    });

    let table_rows = points
        .iter()
        .enumerate()
        .map(|(i, &(x, y))| {
            let note = notes.get(i).cloned().unwrap_or_default();
            view! {
                <tr>
                    <td>{x_kind.tick(x)}</td>
                    <td class="num">{fmt_dec(y, decimals)}</td>
                    <td>{note}</td>
                </tr>
            }
        })
        .collect_view();

    // Hover layer: nearest point by x, a crosshair, a ring on the point and a tooltip.
    let hover = RwSignal::new(None::<usize>);
    let hit = NodeRef::<html::Div>::new();
    let pts = StoredValue::new(points);
    let xs_sv = StoredValue::new(xs);
    let ys_sv = StoredValue::new(ys);
    let notes_sv = StoredValue::new(notes);

    let track = move |client_x: f64| {
        let Some(el) = hit.get_untracked() else {
            return;
        };
        let r = el.get_bounding_client_rect();
        if r.width() <= 0.0 {
            return;
        }
        let f = (client_x - r.left()) / r.width() * 100.0;
        let i = xs_sv.with_value(|xs| nearest(xs, f));
        if hover.get_untracked() != Some(i) {
            hover.set(Some(i));
        }
    };
    let on_key = move |ev: web_sys::KeyboardEvent| {
        let cur = hover.get_untracked();
        let next = match ev.key().as_str() {
            "ArrowRight" => cur.map_or(0, |i| (i + 1).min(n - 1)),
            "ArrowLeft" => cur.map_or(n - 1, |i| i.saturating_sub(1)),
            "Home" => 0,
            "End" => n - 1,
            _ => return,
        };
        ev.prevent_default();
        hover.set(Some(next));
    };

    let tip = move || {
        let i = hover.get()?;
        let (x, y) = pts.with_value(|p| p.get(i).copied())?;
        let left = xs_sv.with_value(|v| v[i]);
        let top = ys_sv.with_value(|v| v[i]);
        let note = notes_sv.with_value(|v| v.get(i).cloned());
        let class = if left > 60.0 {
            "chart-tip flip"
        } else {
            "chart-tip"
        };
        Some(view! {
            <div class="chart-crosshair" style=format!("left:{left:.2}%")></div>
            <div class="chart-hover-dot" style=format!("left:{left:.2}%;top:{top:.2}%")></div>
            <div class=class style=format!("left:{left:.2}%")>
                <span class="chart-tip-value">{with_unit(fmt_dec(y, decimals), y_unit)}</span>
                <span class="chart-tip-label">{x_kind.hover(x)}</span>
                {note.map(|t| view! { <span class="chart-tip-label">{t}</span> })}
            </div>
        })
    };

    view! {
        <figure class="chart" aria-label=label>
            <div class="chart-plot" style=format!("height:{height}px")>
                <svg class="chart-svg" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
                    {grid}
                    {reference_svg}
                    <path class="chart-line" d=path vector-effect="non-scaling-stroke"></path>
                </svg>
                {y_labels}
                {x_labels}
                {reference_label}
                {marks}
                {dots}
                <div
                    class="chart-hit"
                    node_ref=hit
                    tabindex="0"
                    role="img"
                    aria-label=format!("{label}. Use the arrow keys to read values.")
                    on:pointermove=move |ev| track(ev.client_x() as f64)
                    on:pointerdown=move |ev| track(ev.client_x() as f64)
                    on:pointerleave=move |_| hover.set(None)
                    on:blur=move |_| hover.set(None)
                    on:keydown=on_key
                >
                    {tip}
                </div>
            </div>
            <details class="chart-table">
                <summary>"Show data table"</summary>
                <table class="table compact">
                    <thead>
                        <tr>
                            <th>{x_kind.header()}</th>
                            <th class="num">{y_unit}</th>
                            <th></th>
                        </tr>
                    </thead>
                    <tbody>{table_rows}</tbody>
                </table>
            </details>
        </figure>
    }
    .into_any()
}

// ---------------------------------------------------------------- bar list

#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub label: String,
    pub value: f64,
    pub display: String,
    pub detail: String,
}

/// Horizontal bars, one series, with direct value labels.
#[component]
pub fn BarList(bars: Vec<Bar>, #[prop(optional)] max: Option<f64>) -> impl IntoView {
    if bars.is_empty() {
        return view! { <p class="muted small">"Not enough data yet."</p> }.into_any();
    }
    let m = max
        .unwrap_or_else(|| bars.iter().map(|b| b.value).fold(0.0, f64::max))
        .max(1e-9);
    let rows = bars
        .into_iter()
        .map(|b| {
            let w = (b.value / m * 100.0).clamp(0.0, 100.0);
            view! {
                <div class="bar-row" title=b.detail>
                    <span class="bar-label">{b.label}</span>
                    <span class="bar-track">
                        <span class="bar-fill" style=format!("width:{w:.1}%")></span>
                    </span>
                    <span class="bar-value">{b.display}</span>
                </div>
            }
        })
        .collect_view();
    view! { <div class="bar-list">{rows}</div> }.into_any()
}

// ---------------------------------------------------------------- keyboard heatmap

/// Statistics for one physical key.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyStat {
    /// Recency-weighted number of presses.
    pub attempts: f64,
    pub error_rate: f64,
    pub avg_ms: Option<f64>,
    /// Characters typed by mistake when this key was expected.
    pub mistypes: Vec<char>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeatMetric {
    Errors,
    Speed,
}

/// Lower edges of heat bins 1..=6 (bin 0 is below the first edge).
const ERROR_EDGES: [f64; 6] = [0.01, 0.02, 0.035, 0.05, 0.08, 0.12];
/// Key time relative to your overall average.
const SPEED_EDGES: [f64; 6] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.45];
const MIN_HEAT_ATTEMPTS: f64 = 5.0;

fn heat_bin(s: &KeyStat, metric: HeatMetric, baseline_ms: f64) -> Option<usize> {
    if s.attempts < MIN_HEAT_ATTEMPTS {
        return None;
    }
    let bin = |v: f64, edges: &[f64; 6]| edges.iter().filter(|&&e| v >= e).count();
    match metric {
        HeatMetric::Errors => Some(bin(s.error_rate, &ERROR_EDGES)),
        HeatMetric::Speed => s
            .avg_ms
            .map(|ms| bin(ms / baseline_ms.max(1.0), &SPEED_EDGES)),
    }
}

fn key_name(c: char) -> String {
    match c {
        ' ' => "Space".into(),
        '\n' => "Enter".into(),
        c if c.is_ascii_lowercase() => c.to_ascii_uppercase().to_string(),
        c => c.to_string(),
    }
}

fn describe_key(c: char, s: Option<&KeyStat>) -> String {
    let name = key_name(c);
    let finger = keyboard::finger(c)
        .map(|f| f.label().to_lowercase())
        .unwrap_or_default();
    match s {
        Some(s) if s.attempts >= 1.0 => {
            let mut t = format!(
                "{name} ({finger}): about {:.0} recent presses, {:.1}% mistakes",
                s.attempts,
                s.error_rate * 100.0
            );
            if let Some(ms) = s.avg_ms {
                t.push_str(&format!(", {ms:.0} ms per press"));
            }
            if !s.mistypes.is_empty() {
                let m: Vec<String> = s.mistypes.iter().map(|c| keyboard::key_label(*c)).collect();
                t.push_str(&format!(". Usually mistyped as {}", m.join(", ")));
            }
            if s.attempts < MIN_HEAT_ATTEMPTS {
                t.push_str(" (not enough presses to rate yet)");
            }
            t
        }
        _ => format!("{name} ({finger}): no data yet"),
    }
}

/// US QWERTY keyboard coloured by mistake rate or speed (sequential blue ramp).
#[component]
pub fn KeyboardHeatmap(
    #[prop(into)] stats: Signal<BTreeMap<char, KeyStat>>,
    /// Your overall average milliseconds per key (for the speed view).
    #[prop(into)]
    baseline_ms: Signal<f64>,
) -> impl IntoView {
    let metric = RwSignal::new(HeatMetric::Errors);
    let selected = RwSignal::new(None::<char>);

    let key = move |kd: &'static KeyDef, flex: f64| {
        let c = kd.base;
        let class = move || {
            let bin = stats.with(|m| {
                m.get(&c)
                    .and_then(|s| heat_bin(s, metric.get(), baseline_ms.get()))
            });
            let mut cls = match bin {
                Some(i) => format!("key h{i}"),
                None => "key nodata".to_string(),
            };
            if c == ' ' {
                cls.push_str(" space");
            }
            if selected.get() == Some(c) {
                cls.push_str(" selected");
            }
            cls
        };
        let aria = move || stats.with(|m| describe_key(c, m.get(&c)));
        let label = if c == ' ' {
            "space".to_string()
        } else {
            key_name(c)
        };
        view! {
            <button
                class=class
                style=format!("flex:{flex} 1 0")
                aria-label=aria
                on:mouseenter=move |_| selected.set(Some(c))
                on:focus=move |_| selected.set(Some(c))
                on:click=move |_| selected.set(Some(c))
            >
                {label}
            </button>
        }
    };
    let deco = |label: &'static str, flex: f64| {
        view! { <div class="key deco" style=format!("flex:{flex} 1 0") aria-hidden="true">{label}</div> }
    };

    let readout = move || match selected.get() {
        Some(c) => {
            let text = stats.with(|m| describe_key(c, m.get(&c)));
            view! { <p class="kb-readout">{text}</p> }.into_any()
        }
        None => {
            view! { <p class="kb-readout muted">"Hover over or tap a key to see its numbers."</p> }
                .into_any()
        }
    };
    let legend_ends = move || match metric.get() {
        HeatMetric::Errors => ("Under 1% mistakes", "12% or more"),
        HeatMetric::Speed => ("Faster than your average", "Slower"),
    };
    let seg = move |m: HeatMetric, text: &'static str| {
        view! {
            <button
                class=move || if metric.get() == m { "seg active" } else { "seg" }
                on:click=move |_| metric.set(m)
            >
                {text}
            </button>
        }
    };

    view! {
        <div class="heatmap">
            <div class="row between wrap">
                <div class="segmented" aria-label="Colour keys by">
                    {seg(HeatMetric::Errors, "Mistakes")}
                    {seg(HeatMetric::Speed, "Speed")}
                </div>
                <div class="heat-legend">
                    <span class="muted small">{move || legend_ends().0}</span>
                    <span class="heat-ramp" aria-hidden="true">
                        {(0..7).map(|i| view! { <span class=format!("heat-swatch h{i}")></span> }).collect_view()}
                    </span>
                    <span class="muted small">{move || legend_ends().1}</span>
                    <span class="heat-swatch nodata" aria-hidden="true"></span>
                    <span class="muted small">"Not enough data"</span>
                </div>
            </div>
            <div class="keyboard" role="group" aria-label="Keyboard heatmap">
                <div class="kb-row">
                    {ROW_NUMBERS.iter().map(|k| key(k, 1.0)).collect_view()}
                    {deco("⌫", 2.0)}
                </div>
                <div class="kb-row">
                    {deco("Tab", 1.5)}
                    {ROW_TOP.iter().map(|k| key(k, if k.base == '\\' { 1.5 } else { 1.0 })).collect_view()}
                </div>
                <div class="kb-row">
                    {deco("Caps", 1.75)}
                    {ROW_HOME.iter().map(|k| key(k, 1.0)).collect_view()}
                    {key(&ENTER, 2.25)}
                </div>
                <div class="kb-row">
                    {deco("Shift", 2.25)}
                    {ROW_BOTTOM.iter().map(|k| key(k, 1.0)).collect_view()}
                    {deco("Shift", 2.75)}
                </div>
                <div class="kb-row">
                    <div class="kb-spacer" style="flex:4 1 0"></div>
                    {key(&SPACE, 7.0)}
                    <div class="kb-spacer" style="flex:4 1 0"></div>
                </div>
            </div>
            {readout}
        </div>
    }
}
