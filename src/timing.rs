//! `--timing`: how long each phase took, reported as HLint's `Timing`
//! module does.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static ON: AtomicBool = AtomicBool::new(false);
static LOUD: AtomicBool = AtomicBool::new(false);

/// `--verbose`: print each phase as it is timed.
pub fn enable_loud() {
    LOUD.store(true, Ordering::Relaxed);
    enable();
}
static TIMES: Mutex<Option<HashMap<(String, String), f64>>> = Mutex::new(None);

/// Start recording timings.
pub fn enable() {
    ON.store(true, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Add time spent on an item of a category.
pub fn record(category: &str, item: &str, secs: f64) {
    if !on() {
        return;
    }
    let mut t = TIMES.lock().unwrap();
    *t.get_or_insert_with(HashMap::new).entry((category.to_string(), item.to_string())).or_default() += secs;
}

/// Run an action, recording its time.
pub fn timed<T>(category: &str, item: &str, f: impl FnOnce() -> T) -> T {
    if !on() {
        return f();
    }
    let loud = LOUD.load(Ordering::Relaxed) && category != "Hint";
    if loud {
        use std::io::Write;
        print!("# {} of {}... ", category, item);
        let _ = std::io::stdout().flush();
    }
    let start = std::time::Instant::now();
    let r = f();
    let secs = start.elapsed().as_secs_f64();
    record(category, item, secs);
    if loud {
        println!("took {}", show_duration(secs));
    }
    r
}

/// `showDuration` from the extra package.
pub fn show_duration(x: f64) -> String {
    let f = |x: f64, m: &str, s: &str| {
        let r = x.round() as i64;
        let (ms, ss) = (r / 60, r % 60);
        format!("{}{}{}{}{}", ms, m, if ss < 10 { "0" } else { "" }, ss, s)
    };
    if x >= 3600.0 {
        f(x / 60.0, "h", "m")
    } else if x >= 60.0 {
        f(x, "m", "s")
    } else {
        format!("{:.2}s", x)
    }
}

/// `printTimings`: each category, the slowest first, then the totals.
pub fn report() -> String {
    let t = TIMES.lock().unwrap();
    let mut cats: HashMap<&str, Vec<(&str, f64)>> = HashMap::new();
    if let Some(m) = t.as_ref() {
        for ((c, i), s) in m {
            cats.entry(c.as_str()).or_default().push((i.as_str(), *s));
        }
    }
    let total = |xs: &[(&str, f64)]| xs.iter().map(|x| x.1).sum::<f64>();
    let mut items: Vec<(&str, Vec<(&str, f64)>)> = cats.into_iter().collect();
    items.sort_by(|a, b| total(&a.1).partial_cmp(&total(&b.1)).unwrap().then(a.0.cmp(b.0)));
    let totals: Vec<(&str, f64)> = items.iter().map(|(c, xs)| (*c, total(xs))).collect();
    items.push(("TOTAL", totals));
    let mut blocks = Vec::new();
    for (cat, mut xs) in items {
        xs.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(b.0)));
        let shown: Vec<(String, f64)> = if xs.len() > 10 {
            let mut v: Vec<(String, f64)> = xs[..9].iter().map(|(a, b)| (a.to_string(), *b)).collect();
            v.push((format!("Other items ({})", xs.len() - 9), total(&xs[9..])));
            v
        } else {
            xs.iter().map(|(a, b)| (a.to_string(), *b)).collect()
        };
        let mut lines = vec![format!("Timing {}", cat)];
        for (a, b) in &shown {
            lines.push(format!("  {} {}", show_duration(*b), a));
        }
        lines.push(format!("  {} TOTAL", show_duration(shown.iter().map(|x| x.1).sum())));
        blocks.push(lines.join("\n"));
    }
    format!("{}\n\n", blocks.join("\n\n"))
}
