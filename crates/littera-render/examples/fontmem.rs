//! Report memory held by the font database (fonts vs everything else).
fn rss() -> String {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines()
        .filter(|l| l.starts_with("VmRSS") || l.starts_with("VmHWM"))
        .collect::<Vec<_>>()
        .join(" | ")
}
fn main() {
    println!("before: {}", rss());
    let fs = cosmic_text::FontSystem::new();
    println!("faces={} after: {}", fs.db().len(), rss());
    let fams: Vec<_> = fs
        .db()
        .faces()
        .take(3)
        .map(|f| format!("{:?}", f.families))
        .collect();
    println!("sample: {:?}", fams);
}
